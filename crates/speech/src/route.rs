//! Which pack a dictation runs in, and in which of its languages: Telegram's routes
//! (`DictationAsr.route`, `routeFor`, `routeAmong`, `lidLanguages`) with Auto-Detect on, among
//! the packs on this Mac only, as Telegram's dictation never downloads one by itself.
//!
//! The candidates are the keyboard's languages, the current one first, else the Mac's own
//! (`DictationLanguages.collect`). A dictation starts in the pack of the first candidate one has,
//! in that candidate and the others the pack has (tinyasr picks among them itself); with none,
//! in the first pack there, in all its languages. tinylid's verdicts then move it.

use crate::packs::Pack;
use crate::text::base;

/// A pack and the languages to recognize in with it, the first where it starts.
#[derive(Clone, Debug, PartialEq)]
pub struct Route {
    pub pack: &'static Pack,
    pub languages: Vec<String>,
}

impl Route {
    pub fn first(&self) -> &str {
        self.languages.first().map_or("", String::as_str)
    }
}

/// The packs a dictation can use and its candidate languages.
#[derive(Clone, Debug)]
pub struct Router {
    installed: Vec<&'static Pack>,
    candidates: Vec<String>,
}

impl Router {
    /// `installed` in the settings' order; `candidates` as language tags ("ru-RU"), most likely
    /// first.
    pub fn new(installed: Vec<&'static Pack>, candidates: &[String]) -> Self {
        let mut bases: Vec<String> = Vec::new();
        for candidate in candidates {
            let language = base(candidate);
            if !language.is_empty() && language != "und" && !bases.contains(&language) {
                bases.push(language);
            }
        }
        Self {
            installed,
            candidates: bases,
        }
    }

    pub fn candidates(&self) -> &[String] {
        &self.candidates
    }

    /// Where a dictation starts; `None` without a pack.
    pub fn route(&self) -> Option<Route> {
        for candidate in &self.candidates {
            if self.installed.iter().any(|pack| pack.has(candidate)) {
                return Some(self.route_from(candidate, &self.candidates));
            }
        }
        let pack = self.installed.first()?;
        Some(Route {
            pack,
            languages: pack.languages.iter().map(|code| code.to_string()).collect(),
        })
    }

    /// `first`'s pack (for a language in several, as English: the one with most of `others`,
    /// the first of equals), in `first` and those of `others` it has.
    fn route_from(&self, first: &str, others: &[String]) -> Route {
        let mut best: Option<(usize, &'static Pack)> = None;
        for pack in self.installed.iter().filter(|pack| pack.has(first)) {
            let score = others
                .iter()
                .filter(|other| other.as_str() != first && pack.has(other))
                .count();
            if best.is_none_or(|(best, _)| score > best) {
                best = Some((score, pack));
            }
        }
        let pack = best.map_or(self.installed[0], |(_, pack)| pack);
        let mut languages = vec![first.to_string()];
        for other in others {
            if other != first && pack.has(other) {
                languages.push(other.clone());
            }
        }
        Route { pack, languages }
    }

    /// The pack tinylid's `language` would be recognized with from `base` on: `base`'s if it has
    /// it, else another pack there with it, as [`Self::allowed`] lets.
    fn pack_for(&self, language: &str, base: &Route) -> Option<&'static Pack> {
        if base.pack.has(language) && self.allowed(language, base.pack) {
            return Some(base.pack);
        }
        self.installed
            .iter()
            .copied()
            .find(|pack| pack.has(language) && self.allowed(language, pack))
    }

    /// `language` of `pack` may be recognized: English, a candidate, or any language when the
    /// candidates have no other of `pack`'s than English. An English and Russian keyboard with
    /// English, Russian, Ukrainian: no Ukrainian, which is there only because Russian is
    /// (Telegram's `[ASR-LANG-SIBLING]`).
    fn allowed(&self, language: &str, pack: &Pack) -> bool {
        if language == "en"
            || self
                .candidates
                .iter()
                .any(|candidate| candidate == language)
        {
            return true;
        }
        !self
            .candidates
            .iter()
            .any(|candidate| candidate != "en" && pack.has(candidate))
    }

    /// `route` with the candidates its pack has that it lacks, for hearing the capture again
    /// when it heard no words: tinylid may have taken the speech for a language outside the
    /// candidates and left the dictation in one that isn't it. `None` when it has them all.
    pub fn widened(&self, route: &Route) -> Option<Route> {
        let mut languages = route.languages.clone();
        for candidate in &self.candidates {
            if route.pack.has(candidate) && !languages.contains(candidate) {
                languages.push(candidate.clone());
            }
        }
        (languages.len() > route.languages.len()).then(|| Route {
            pack: route.pack,
            languages,
        })
    }

    /// The route for tinylid's sure `language`, or `None` to stay.
    pub fn route_for(&self, language: &str, base: &Route) -> Option<Route> {
        let pack = self.pack_for(language, base)?;
        Some(Route {
            pack,
            languages: vec![language.to_string()],
        })
    }

    /// The languages tinylid picks among: the candidates, and those of `lid_languages` there's a
    /// pack for from `base`. The rest give their probability to their closest of these.
    pub fn lid_languages(&self, lid_languages: &[String], base: &Route) -> Vec<String> {
        let mut out = self.candidates.clone();
        for language in lid_languages {
            if !out.contains(language) && self.pack_for(language, base).is_some() {
                out.push(language.clone());
            }
        }
        out
    }

    /// tinylid isn't sure (a short phrase): the languages it gives at least 10% that a pack
    /// takes, in the pack holding most of their probability, most likely first, and `base`'s
    /// first language if that pack has it. tinyasr decodes in each and keeps the surest.
    pub fn route_among(
        &self,
        lid_languages: &[String],
        probabilities: &[f32],
        base: &Route,
    ) -> Option<Route> {
        if lid_languages.len() != probabilities.len() || self.installed.is_empty() {
            return None;
        }
        let packs: Vec<Option<&'static Pack>> = lid_languages
            .iter()
            .zip(probabilities)
            .map(|(language, probability)| {
                (*probability >= 0.1)
                    .then(|| self.pack_for(language, base))
                    .flatten()
            })
            .collect();
        let mut mass = vec![0f32; self.installed.len()];
        for (pack, probability) in packs.iter().zip(probabilities) {
            if let Some(pack) = pack
                && let Some(index) = self
                    .installed
                    .iter()
                    .position(|installed| installed == pack)
            {
                mass[index] += probability;
            }
        }
        let mut best = 0;
        for index in 1..mass.len() {
            if mass[index] > mass[best] {
                best = index;
            }
        }
        if mass[best] == 0. {
            return None;
        }
        let pack = self.installed[best];
        let mut order: Vec<usize> = (0..probabilities.len()).collect();
        order.sort_by(|left, right| probabilities[*right].total_cmp(&probabilities[*left]));
        let mut languages: Vec<String> = order
            .into_iter()
            .filter(|index| probabilities[*index] >= 0.1 && packs[*index] == Some(pack))
            .map(|index| lid_languages[index].clone())
            .collect();
        let current = base.first();
        if pack.has(current) && !languages.iter().any(|language| language == current) {
            languages.push(current.to_string());
        }
        Some(Route { pack, languages })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packs::pack;

    fn packs(ids: &[&str]) -> Vec<&'static Pack> {
        ids.iter().filter_map(|id| pack(id)).collect()
    }

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| item.to_string()).collect()
    }

    #[test]
    fn a_route_without_words_widens_to_the_candidates_its_pack_has() {
        let router = Router::new(packs(&["uz"]), &strings(&["en-US", "uz", "ru"]));
        let english = router.route_for("en", &router.route().unwrap()).unwrap();
        assert_eq!(english.languages, ["en"]);
        let wider = router.widened(&english).expect("Uzbek too");
        assert_eq!(wider.languages, ["en", "uz"]);
        assert!(router.widened(&wider).is_none(), "nothing more to add");
    }

    #[test]
    fn starts_in_the_first_candidate_a_pack_has() {
        let router = Router::new(
            packs(&["en-es-it-pt", "en-ru-uk", "uz"]),
            &strings(&["ru-RU", "en-US", "uz-Latn-UZ"]),
        );
        assert_eq!(router.candidates(), ["ru", "en", "uz"]);
        let route = router.route().expect("a route");
        assert_eq!(route.pack.id, "en-ru-uk");
        assert_eq!(route.languages, ["ru", "en"]);

        // English is in two packs: the one with more of the candidates wins.
        let router = Router::new(packs(&["en-es-it-pt", "en-ru-uk"]), &strings(&["en", "ru"]));
        let route = router.route().expect("a route");
        assert_eq!(
            (route.pack.id, route.languages),
            ("en-ru-uk", strings(&["en", "ru"]))
        );
    }

    #[test]
    fn without_a_candidate_starts_in_the_first_pack_there() {
        let router = Router::new(packs(&["uz", "en-ru-uk"]), &strings(&["fr-FR"]));
        let route = router.route().expect("a route");
        // In all its languages: the Uzbek pack has English too.
        assert_eq!(
            (route.pack.id, route.languages),
            ("uz", strings(&["en", "uz"]))
        );
        assert_eq!(Router::new(Vec::new(), &strings(&["en"])).route(), None);
    }

    #[test]
    fn a_sure_language_moves_to_its_pack_but_not_to_a_sibling_the_keyboard_lacks() {
        let router = Router::new(packs(&["en-ru-uk", "uz"]), &strings(&["en", "ru"]));
        let base = router.route().expect("a route");
        let uzbek = router.route_for("uz", &base).expect("uz has a pack");
        assert_eq!((uzbek.pack.id, uzbek.languages), ("uz", strings(&["uz"])));
        // Ukrainian is in en-ru-uk only because Russian is: not on an English, Russian keyboard.
        assert_eq!(router.route_for("uk", &base), None);
        assert_eq!(router.route_for("de", &base), None);
        assert_eq!(
            router.lid_languages(&strings(&["en", "ru", "uk", "uz", "de"]), &base),
            strings(&["en", "ru", "uz"])
        );
    }

    #[test]
    fn an_unsure_verdict_routes_among_the_likely_languages_of_one_pack() {
        let router = Router::new(packs(&["en-ru-uk", "uz"]), &strings(&["en", "ru", "uz"]));
        let base = router.route().expect("a route");
        let languages = strings(&["en", "ru", "uz", "other"]);
        let route = router
            .route_among(&languages, &[0.15, 0.4, 0.35, 0.1], &base)
            .expect("a route");
        assert_eq!(
            (route.pack.id, route.languages),
            ("en-ru-uk", strings(&["ru", "en"]))
        );
        let route = router
            .route_among(&languages, &[0.05, 0.05, 0.8, 0.1], &base)
            .expect("a route");
        // With the current first language, which the Uzbek pack has too.
        assert_eq!(
            (route.pack.id, route.languages),
            ("uz", strings(&["uz", "en"]))
        );
        assert_eq!(
            router.route_among(&languages, &[0., 0., 0., 1.], &base),
            None
        );
    }
}
