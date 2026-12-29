//! Checking a design before it's published, and carrying the user's picks over to its next
//! version by variant name, apart from the store that keeps them.

use std::collections::{BTreeMap, HashSet};

use agentz_protocol::artifacts::{
    Design, DesignPicks, DesignTopic, TODAY, TopicPicks, VariantChange,
};
use anyhow::{Result, ensure};

/// The most a comment holds, and a design's words in all.
const MAX_COMMENT_CHARS: usize = 4_000;
const MAX_DESIGN_CHARS: usize = 200_000;

/// What agentZ checks before publishing a design (topic 23 B): every name given once, today's
/// key left to today's, and every picture and page named among the files.
pub(super) fn check_design(design: &Design, files: &[(String, Vec<u8>)]) -> Result<()> {
    ensure!(
        !design.topics.is_empty(),
        "a design needs at least one topic"
    );
    let mut topics = HashSet::new();
    let mut words = design.intro.len();
    for (index, topic) in design.topics.iter().enumerate() {
        let number = index + 1;
        ensure!(
            !topic.title.trim().is_empty(),
            "topic {number} needs a title"
        );
        ensure!(
            topics.insert(topic.title.trim().to_lowercase()),
            "two topics are called {:?}",
            topic.title
        );
        ensure!(
            !topic.variants.is_empty(),
            "topic {number} ({}) has no variants",
            topic.title
        );
        ensure!(
            !(topic.multi && topic.today.is_some()),
            "topic {number} ({}) is multi, so it has no today's version",
            topic.title
        );
        let mut names = HashSet::new();
        for variant in topic.today.iter().chain(&topic.variants) {
            ensure!(
                !variant.name.trim().is_empty(),
                "every variant in topic {number} needs a name"
            );
            words += variant.name.len()
                + variant.description.len()
                + variant.good.len()
                + variant.cost.len();
            for name in [&variant.picture, &variant.page, &variant.phone_picture]
                .into_iter()
                .flatten()
            {
                ensure!(
                    files.iter().any(|(file, _)| file == name),
                    "{name} isn't among the design's files"
                );
            }
            // A multi topic's features can be told in words alone.
            ensure!(
                topic.multi
                    || variant.picture.is_some()
                    || variant.page.is_some()
                    || variant.phone_picture.is_some(),
                "{:?} in topic {number} needs a picture or a page",
                variant.name
            );
        }
        for variant in &topic.variants {
            ensure!(
                !variant.name.eq_ignore_ascii_case(TODAY),
                "a variant can't be called {TODAY:?}; give what's there now as the topic's today"
            );
            ensure!(
                names.insert(variant.name.to_lowercase()),
                "two variants in topic {number} are called {:?}",
                variant.name
            );
        }
        if let Some(recommended) = &topic.recommended {
            ensure!(
                topic.variant(recommended).is_some(),
                "topic {number} recommends {recommended:?}, which isn't one of its variants"
            );
        }
    }
    ensure!(
        words <= MAX_DESIGN_CHARS,
        "the design's words are over {MAX_DESIGN_CHARS} characters"
    );
    Ok(())
}

/// The picks of the version before, moved to this one by variant name (topic 19 A): a changed
/// variant is marked Changed and a new one New; one that's gone takes its pick and comment with
/// it. A submitted design waits for the user again. `is_same_file` says whether the old
/// version's file of a name holds these bytes.
pub(super) fn carry_over(
    old: &Design,
    old_picks: &DesignPicks,
    old_version: u32,
    design: &mut Design,
    files: &[(String, Vec<u8>)],
    is_same_file: impl Fn(&str, &[u8]) -> bool,
) -> DesignPicks {
    let file = |name: &Option<String>| -> Option<&[u8]> {
        let name = name.as_ref()?;
        files
            .iter()
            .find(|(file, _)| file == name)
            .map(|(_, bytes)| bytes.as_slice())
    };
    let several = design.topics.len() > 1 || old.topics.len() > 1;
    let mut picks = DesignPicks {
        topics: Vec::with_capacity(design.topics.len()),
        submitted_at: None,
        sent: false,
        carried_from: None,
        dropped: Vec::new(),
    };
    let mut gone = Vec::new();
    let mut matched = vec![false; old.topics.len()];
    let titles: HashSet<String> = design
        .topics
        .iter()
        .map(|topic| topic.title.clone())
        .collect();
    for (index, topic) in design.topics.iter_mut().enumerate() {
        let old_index = old
            .topics
            .iter()
            .position(|old_topic| old_topic.title == topic.title)
            .or_else(|| {
                // A renamed topic in the same place is the same topic. One whose title is still
                // in the design wasn't renamed: this is a new topic put in front of it.
                old.topics
                    .get(index)
                    .filter(|old_topic| !titles.contains(&old_topic.title))
                    .map(|_| index)
            })
            .filter(|old_index| !matched[*old_index]);
        let Some(old_index) = old_index else {
            for variant in &mut topic.variants {
                variant.change = Some(VariantChange::New);
            }
            picks.topics.push(TopicPicks::default());
            continue;
        };
        matched[old_index] = true;
        let old_topic = &old.topics[old_index];
        let prefix = if several {
            format!("{}: ", topic.title)
        } else {
            String::new()
        };
        let same = |new: &agentz_protocol::artifacts::DesignVariant,
                    before: &agentz_protocol::artifacts::DesignVariant| {
            new.description == before.description
                && new.good == before.good
                && new.cost == before.cost
                && [
                    (&new.picture, &before.picture),
                    (&new.page, &before.page),
                    (&new.phone_picture, &before.phone_picture),
                ]
                .into_iter()
                .all(|(new_name, old_name)| match (new_name, old_name) {
                    (None, None) => true,
                    (Some(_), Some(old_name)) => {
                        file(new_name).is_some_and(|new| is_same_file(old_name, new))
                    }
                    _ => false,
                })
        };
        if let (Some(today), Some(before)) = (&mut topic.today, &old_topic.today) {
            today.change = (!same(today, before)).then_some(VariantChange::Changed);
        }
        for variant in &mut topic.variants {
            variant.change = match old_topic
                .variants
                .iter()
                .find(|before| before.name == variant.name)
            {
                Some(before) => (!same(variant, before)).then_some(VariantChange::Changed),
                None => Some(VariantChange::New),
            };
        }
        for (old_place, before) in old_topic.variants.iter().enumerate() {
            if topic.variant(&before.name).is_none() {
                gone.push(format!(
                    "{prefix}{}. {}",
                    DesignTopic::letter(old_place),
                    before.name
                ));
            }
        }
        let before = old_picks.topic(old_index);
        let exists = |key: &String| topic.variant(key).is_some();
        let mut topic_picks = TopicPicks {
            comments: before
                .comments
                .iter()
                .filter(|(key, _)| exists(key))
                .map(|(key, comment)| (key.clone(), comment.clone()))
                .collect(),
            ..TopicPicks::default()
        };
        // What the topic was before decides what comes over: a topic that has changed between
        // pick one and pick any keeps its comments only.
        if topic.multi && old_topic.multi {
            topic_picks.wanted = before
                .wanted
                .iter()
                .filter(|key| exists(key))
                .cloned()
                .collect();
            topic_picks.none = before.none;
        } else if !topic.multi && !old_topic.multi {
            topic_picks.pick = before.pick.clone().filter(exists);
            topic_picks.also = before
                .also
                .iter()
                .filter(|key| exists(key) && Some(*key) != before.pick.as_ref())
                .cloned()
                .collect();
        }
        for key in before.pick.iter().chain(&before.wanted) {
            if !exists(key) {
                picks
                    .dropped
                    .push(format!("{prefix}{}", old_topic.label(key)));
            }
        }
        picks.topics.push(topic_picks);
    }
    design.gone = gone;
    if old_picks
        .topics
        .iter()
        .any(|topic| *topic != TopicPicks::default())
    {
        picks.carried_from = Some(old_version);
    }
    picks
}

/// A topic's picks as the page sent them, checked against the design: only its variants, the
/// pick not also an Also, what's wanted once each in the topic's order, comments trimmed and
/// empty ones dropped.
pub(super) fn clean_picks(topic: &DesignTopic, picks: TopicPicks) -> Result<TopicPicks> {
    let known = |key: &String| topic.variant(key).is_some();
    if topic.multi {
        ensure!(
            picks.pick.is_none() && picks.also.is_empty(),
            "topic {:?} is pick any: mark what's wanted, not a pick",
            topic.title
        );
    } else {
        ensure!(
            picks.wanted.is_empty() && !picks.none,
            "topic {:?} is pick one: it has no wanted or none of these",
            topic.title
        );
    }
    for key in &picks.wanted {
        ensure!(known(key), "{key:?} isn't one of the topic's variants");
    }
    let wanted: Vec<String> = topic
        .variants
        .iter()
        .filter(|variant| picks.wanted.contains(&variant.name))
        .map(|variant| variant.name.clone())
        .collect();
    if let Some(pick) = &picks.pick {
        ensure!(known(pick), "{pick:?} isn't one of the topic's variants");
    }
    let mut also = Vec::new();
    for key in picks.also {
        ensure!(known(&key), "{key:?} isn't one of the topic's variants");
        if Some(&key) != picks.pick.as_ref() && !also.contains(&key) {
            also.push(key);
        }
    }
    let mut comments = BTreeMap::new();
    for (key, comment) in picks.comments {
        ensure!(known(&key), "{key:?} isn't one of the topic's variants");
        let comment = comment.trim();
        ensure!(
            comment.chars().count() <= MAX_COMMENT_CHARS,
            "a comment is over {MAX_COMMENT_CHARS} characters"
        );
        if !comment.is_empty() {
            comments.insert(key, comment.to_string());
        }
    }
    Ok(TopicPicks {
        pick: picks.pick,
        also,
        none: picks.none && wanted.is_empty(),
        wanted,
        comments,
    })
}
