//! What the web app's tab says of the threads while the user is in another one
//! (`design/web-tab`): its icon's mark, for every project's threads, and its title. The browser's
//! side is `browser.rs`' `sync_tab`; what it shows is worked out here, on every target, to be
//! tested headlessly.

use gpui::App;

use super::Shell;
use crate::machines::ThreadCounts;
use crate::project_store::ThreadStatus;
use crate::web_routes::Route;

/// The page's own icon, which the marks are drawn over: a favicon drawn from an SVG loads
/// nothing else, so it's all in one.
const ICON: &str = include_str!("../../../../site/icon.svg");

/// The mark over the icon: what needs the user, then what works, then what finished.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TabMark {
    NeedsUser(usize),
    Working,
    Finished,
}

impl TabMark {
    pub(super) fn of(counts: ThreadCounts) -> Option<Self> {
        match counts {
            ThreadCounts { waiting: 1.., .. } => Some(Self::NeedsUser(counts.waiting)),
            ThreadCounts { working: 1.., .. } => Some(Self::Working),
            ThreadCounts { finished: 1.., .. } => Some(Self::Finished),
            _ => None,
        }
    }

    /// The icon with the mark: a red number (t3code's favicon badge), or a dot, blue or green.
    pub(super) fn icon(self) -> String {
        let dot = |color: &str| {
            format!(
                "<circle cx=\"790\" cy=\"790\" r=\"234\" fill=\"#1f2023\"/>\
                 <circle cx=\"790\" cy=\"790\" r=\"180\" fill=\"{color}\"/>"
            )
        };
        let mark = match self {
            Self::NeedsUser(count) => {
                let label = if count > 9 {
                    "9+".to_string()
                } else {
                    count.to_string()
                };
                format!(
                    "<circle cx=\"760\" cy=\"264\" r=\"264\" fill=\"#e5484d\"/>\
                     <text x=\"760\" y=\"370\" font-family=\"sans-serif\" font-size=\"300\" \
                     font-weight=\"700\" fill=\"white\" text-anchor=\"middle\">{label}</text>"
                )
            }
            Self::Working => dot("#3b9eff"),
            Self::Finished => dot("#30a46c"),
        };
        format!("{}{mark}</svg>", ICON.trim_end().trim_end_matches("</svg>"))
    }
}

impl Shell {
    /// The tab's title at a route: the route's own, after what there is to do for the user. A
    /// draft has no name to show yet, so it says how many threads work, as no thread does.
    pub(super) fn tab_title(&self, route: Route, counts: ThreadCounts, cx: &App) -> String {
        let title = self.route_title(route, cx);
        let (is_unnamed, has_finished) = match route {
            Route::Settings | Route::Usage | Route::Stats => return title,
            Route::Home => (true, false),
            Route::Thread(key) => {
                let store = self.machines.read(cx).projects(key.machine, cx);
                let store = store.as_ref().map(|store| store.read(cx));
                (
                    store
                        .and_then(|store| store.thread(key.thread))
                        .is_none_or(|thread| thread.is_draft),
                    store.and_then(|store| store.thread_status(key.thread))
                        == Some(ThreadStatus::Completed),
                )
            }
        };
        match counts {
            ThreadCounts { waiting: 1.., .. } => format!("({}) {title}", counts.waiting),
            ThreadCounts { working: 1.., .. } if is_unnamed => {
                format!("{} working · agentZ", counts.working)
            }
            _ if has_finished => format!("✓ {title}"),
            _ => title,
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::super::mobile_tests::init_shell_with_thread;
    use super::*;
    use crate::machines::Machines;

    fn counts(waiting: usize, working: usize, finished: usize) -> ThreadCounts {
        ThreadCounts {
            waiting,
            working,
            finished,
        }
    }

    #[test]
    fn the_icon_says_the_most_pressing() {
        assert_eq!(TabMark::of(counts(0, 0, 0)), None);
        assert_eq!(TabMark::of(counts(0, 0, 4)), Some(TabMark::Finished));
        assert_eq!(TabMark::of(counts(0, 1, 4)), Some(TabMark::Working));
        assert_eq!(TabMark::of(counts(2, 1, 4)), Some(TabMark::NeedsUser(2)));
        // One picture still: a second end tag, and the browser shows no icon at all.
        let icon = TabMark::NeedsUser(12).icon();
        assert!(icon.contains(">9+</text></svg>"));
        assert_eq!(icon.matches("</svg>").count(), 1);
    }

    /// Only what the user would act on comes before a thread's name; with none open, there's
    /// room to say how many work.
    #[gpui::test]
    fn the_title_says_what_there_is_to_do(cx: &mut TestAppContext) {
        let key = init_shell_with_thread(cx);
        let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
        cx.run_until_parked();
        let title = |route: Route, counts: ThreadCounts, cx: &mut gpui::VisualTestContext| {
            shell.read_with(cx, |shell, cx| shell.tab_title(route, counts, cx))
        };
        let thread = Route::Thread(key);
        assert_eq!(
            title(thread, counts(0, 3, 0), cx),
            "Fix mobile layout · agentZ"
        );
        assert_eq!(
            title(thread, counts(2, 3, 0), cx),
            "(2) Fix mobile layout · agentZ"
        );
        assert_eq!(
            title(Route::Home, counts(0, 3, 1), cx),
            "3 working · agentZ"
        );
        assert_eq!(title(Route::Home, counts(2, 3, 1), cx), "(2) agentZ");
        assert_eq!(title(Route::Home, counts(0, 0, 1), cx), "agentZ");
        assert_eq!(
            title(Route::Settings, counts(2, 3, 1), cx),
            "Settings · agentZ"
        );

        // Its turn ends while another view shows, and it's looked at after.
        let store = cx.update(|_, cx| {
            Machines::global(cx)
                .read(cx)
                .projects(key.machine, cx)
                .expect("the machine")
        });
        store.update(cx, |store, cx| {
            let mut thread = store.thread(key.thread).expect("the thread").clone();
            thread.completed_at = Some(crate::clock::now());
            let snapshot = projects::ProjectsSnapshot {
                projects: store.projects().to_vec(),
                threads: vec![thread],
                ..Default::default()
            };
            store.set_snapshot(snapshot, cx);
        });
        assert_eq!(
            title(thread, counts(0, 1, 1), cx),
            "✓ Fix mobile layout · agentZ"
        );
        store.update(cx, |store, cx| store.mark_viewed(key.thread, cx));
        assert_eq!(
            title(thread, counts(0, 0, 0), cx),
            "Fix mobile layout · agentZ"
        );
    }
}
