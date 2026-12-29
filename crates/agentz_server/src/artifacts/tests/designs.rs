//! Designs' tests: checking one, its picks and what's wanted carried over, and the text an
//! agent reads.

use agentz_protocol::artifacts::{DesignState, DesignTopic, DesignVariant, TODAY, VariantChange};

use super::super::*;
use super::{design, variant};

#[test]
fn a_design_is_checked_before_it_is_published() {
    let temp = tempfile::tempdir().expect("tempdir");
    let mut store = ArtifactStore::load_for_test(temp.path());
    let mut publish = design(
        None,
        &[("Three tiers", "", b"a"), ("Three tiers", "", b"b")],
    );
    assert!(
        store.publish_now(publish).is_err(),
        "two variants of one name"
    );
    publish = design(None, &[("today", "", b"a")]);
    assert!(store.publish_now(publish).is_err(), "today is today's");
    publish = design(None, &[("Three tiers", "", b"a")]);
    if let Content::Design { files, .. } = &mut publish.content {
        files.clear();
    }
    assert!(
        store.publish_now(publish).is_err(),
        "a picture that isn't there"
    );
    assert!(store.artifacts().is_empty());
}

#[test]
fn picks_carry_over_to_the_next_version_by_name() {
    let temp = tempfile::tempdir().expect("tempdir");
    let mut store = ArtifactStore::load_for_test(temp.path());
    let (id, _) = store
        .publish_now(design(
            None,
            &[
                ("Three tiers", "Cards", b"a"),
                ("Compare table", "A table", b"b"),
                ("One plan", "One", b"d"),
            ],
        ))
        .expect("publish");
    let artifact = store.get(&id).expect("design");
    assert_eq!(
        artifact.design.as_ref().map(DesignState::status),
        Some("Waiting for you".to_string())
    );
    store
        .set_picks(
            &id,
            1,
            0,
            TopicPicks {
                pick: Some("One plan".to_string()),
                also: vec!["Compare table".to_string(), "One plan".to_string()],
                comments: [
                    ("Compare table".to_string(), " Yearly first. ".to_string()),
                    ("Three tiers".to_string(), " ".to_string()),
                ]
                .into(),
                ..TopicPicks::default()
            },
        )
        .expect("picks");
    let picks = store.read_picks(&id, 1);
    assert_eq!(picks.topic(0).also, vec!["Compare table".to_string()]);
    assert_eq!(picks.comments(), 1);
    // Typing goes on in the comment: it's kept, and no client is sent the list again.
    let revision = store.revision();
    let mut typed = picks.topic(0);
    typed.comments.insert(
        "Compare table".to_string(),
        "Yearly first, please.".to_string(),
    );
    store
        .set_picks(&id, 1, 0, typed.clone())
        .expect("a comment");
    assert_eq!(store.read_picks(&id, 1).topic(0), typed);
    assert_eq!(store.revision(), revision);
    store.submit(&id, 1, false).expect("submit");
    assert_eq!(
        store
            .get(&id)
            .and_then(|artifact| artifact.design.clone())
            .map(|state| state.status()),
        Some("Decided".to_string())
    );

    // v2: the table changed, One plan is gone, and Slider is new.
    store
        .publish_now(design(
            Some(id.clone()),
            &[
                ("Three tiers", "Cards", b"a"),
                ("Compare table", "A table", b"b2"),
                ("Slider", "Slide", b"c"),
            ],
        ))
        .expect("v2");
    let design = store.read_design(&id, 2).expect("v2's design");
    let changes: Vec<Option<VariantChange>> = design.topics[0]
        .variants
        .iter()
        .map(|variant| variant.change)
        .collect();
    assert_eq!(
        changes,
        vec![None, Some(VariantChange::Changed), Some(VariantChange::New)]
    );
    assert_eq!(design.gone, vec!["C. One plan".to_string()]);
    let picks = store.read_picks(&id, 2);
    assert_eq!(picks.topic(0).pick, None, "the gone variant took its pick");
    assert_eq!(picks.topic(0).also, vec!["Compare table".to_string()]);
    assert_eq!(
        picks
            .topic(0)
            .comments
            .get("Compare table")
            .map(String::as_str),
        Some("Yearly first, please.")
    );
    assert_eq!(picks.dropped, vec!["C. One plan".to_string()]);
    assert_eq!(picks.carried_from, Some(1));
    assert_eq!(picks.submitted_at, None, "it waits for the user again");
    // v1 keeps its own.
    assert!(store.read_picks(&id, 1).submitted_at.is_some());
    assert!(store.set_picks(&id, 1, 0, TopicPicks::default()).is_err());
}

/// A topic put in front of others leaves them their picks, and one renamed in its place keeps
/// its own.
#[test]
fn a_topic_keeps_its_picks_wherever_it_moves() {
    let design = |titles: &[&str]| Design {
        topics: titles
            .iter()
            .map(|title| DesignTopic {
                title: title.to_string(),
                variants: vec![variant("A", ""), variant("B", "")],
                ..DesignTopic::default()
            })
            .collect(),
        ..Design::default()
    };
    let pick = |key: &str| TopicPicks {
        pick: Some(key.to_string()),
        comments: [("B".to_string(), "Rounder.".to_string())].into(),
        ..TopicPicks::default()
    };
    let old = design(&["Plans", "Discount"]);
    let old_picks = DesignPicks {
        topics: vec![pick("B"), pick("A")],
        ..DesignPicks::default()
    };
    let carried = |titles: &[&str]| {
        let mut new = design(titles);
        let picks = carry_over(&old, &old_picks, 1, &mut new, &[], |_, _| false);
        assert_eq!(picks.dropped, Vec::<String>::new());
        assert_eq!(new.gone, Vec::<String>::new());
        let new_variants: Vec<bool> = new
            .topics
            .iter()
            .map(|topic| topic.variants[0].change == Some(VariantChange::New))
            .collect();
        (picks.topics, new_variants)
    };
    assert_eq!(
        carried(&["Header", "Plans", "Discount"]),
        (
            vec![TopicPicks::default(), pick("B"), pick("A")],
            vec![true, false, false]
        )
    );
    assert_eq!(
        carried(&["The plans page", "Discount"]),
        (vec![pick("B"), pick("A")], vec![false, false])
    );
}

#[test]
fn the_agent_reads_the_design_with_its_picks_as_text() {
    let topic = DesignTopic {
        title: "The plans page".to_string(),
        description: "How the plans are laid out.".to_string(),
        today: Some(variant("Today's page", "A plain table.")),
        variants: vec![
            variant("Three tiers", "Cards."),
            DesignVariant {
                good: "Everything at once.".to_string(),
                cost: "Long on a phone.".to_string(),
                page: Some("1-B.html".to_string()),
                phone_picture: Some("1-B-phone.png".to_string()),
                ..variant("Compare table", "Every feature in one table.")
            },
            variant("Slider by size", "One plan priced by size."),
        ],
        recommended: Some("Compare table".to_string()),
        ..DesignTopic::default()
    };
    let other = DesignTopic {
        title: "The yearly discount".to_string(),
        variants: vec![variant("10% off", ""), variant("20% off", "")],
        ..DesignTopic::default()
    };
    let design = Design {
        intro: "Two decisions for the pricing page.".to_string(),
        topics: vec![topic, other],
        gone: Vec::new(),
    };
    let picks = DesignPicks {
        topics: vec![
            TopicPicks {
                pick: Some("Compare table".to_string()),
                also: vec!["Slider by size".to_string()],
                comments: [
                    (
                        "Compare table".to_string(),
                        "Yearly by default.".to_string(),
                    ),
                    (TODAY.to_string(), "Keep its footer.".to_string()),
                ]
                .into(),
                ..TopicPicks::default()
            },
            TopicPicks {
                comments: [("20% off".to_string(), "What do others give?".to_string())].into(),
                ..TopicPicks::default()
            },
        ],
        ..DesignPicks::default()
    };
    let text = design_text(
        "Pricing",
        2,
        "storefront › Design the pricing",
        &design,
        &picks,
    );
    assert_eq!(
        text,
        "# Pricing, v2: 1 of 2 decided, not submitted\n\
         From storefront › Design the pricing. The user's picks and comments so far.\n\
         \n\
         Two decisions for the pricing page.\n\
         \n\
         ## 1. The plans page: B. Compare table, also C. Slider by size\n\
         How the plans are laid out.\n\
         \n\
         **Today's page (today's):** A plain table.\n\
         - Files: Today's page.png (picture)\n\
         - The user's comment: Keep its footer.\n\
         \n\
         **A. Three tiers:** Cards.\n\
         - Files: Three tiers.png (picture)\n\
         \n\
         **B. Compare table (picked, recommended):** Every feature in one table.\n\
         - Good: Everything at once.\n\
         - Cost: Long on a phone.\n\
         - Files: Compare table.png (picture), 1-B.html (page), 1-B-phone.png (phone picture)\n\
         - The user's comment: Yearly by default.\n\
         \n\
         **C. Slider by size (also):** One plan priced by size.\n\
         - Files: Slider by size.png (picture)\n\
         \n\
         ## 2. The yearly discount: not decided\n\
         \n\
         **A. 10% off**\n\
         - Files: 10% off.png (picture)\n\
         \n\
         **B. 20% off**\n\
         - Files: 20% off.png (picture)\n\
         - The user's comment: What do others give?\n"
    );
}

fn features(id: Option<ArtifactId>, names: &[&str]) -> Publish {
    let topic = DesignTopic {
        title: "Features to build".to_string(),
        multi: true,
        variants: names
            .iter()
            .map(|name| DesignVariant {
                name: name.to_string(),
                description: format!("{name}, in words."),
                ..DesignVariant::default()
            })
            .collect(),
        ..DesignTopic::default()
    };
    Publish {
        id,
        title: "Features".to_string(),
        content: Content::Design {
            design: Design {
                topics: vec![topic],
                ..Design::default()
            },
            files: Vec::new(),
        },
        thread_id: ThreadId(1),
        project_id: ProjectId(7),
        agent_id: None,
    }
}

fn wanted(names: &[&str]) -> TopicPicks {
    TopicPicks {
        wanted: names.iter().map(|name| name.to_string()).collect(),
        ..TopicPicks::default()
    }
}

#[test]
fn a_pick_any_topic_is_told_in_words_and_wanted_variant_by_variant() {
    let temp = tempfile::tempdir().expect("tempdir");
    let mut store = ArtifactStore::load_for_test(temp.path());
    let (id, _) = store
        .publish_now(features(None, &["Export", "Search", "Sharing"]))
        .expect("features without pictures");
    let state = |store: &ArtifactStore| {
        store
            .get(&id)
            .and_then(|artifact| artifact.design.clone())
            .expect("design state")
    };
    assert_eq!(state(&store).status(), "Waiting for you");

    // What's wanted is kept once each, in the topic's order.
    store
        .set_picks(&id, 1, 0, wanted(&["Sharing", "Export", "Sharing"]))
        .expect("wanted");
    assert_eq!(
        store.read_picks(&id, 1).topic(0).wanted,
        ["Export".to_string(), "Sharing".to_string()]
    );
    let design = store.read_design(&id, 1).expect("design");
    assert_eq!(state(&store).decided, 1);
    assert_eq!(state(&store).pick.as_deref(), Some("A, C"));

    // Nothing wanted is a decision only when the user says so.
    store
        .set_picks(&id, 1, 0, wanted(&[]))
        .expect("none wanted");
    assert_eq!(state(&store).decided, 0);
    store
        .set_picks(
            &id,
            1,
            0,
            TopicPicks {
                none: true,
                ..wanted(&[])
            },
        )
        .expect("none of these");
    assert_eq!(state(&store).decided, 1);
    assert_eq!(state(&store).pick.as_deref(), Some("none of these"));
    assert_eq!(
        submit_summary(&design, &store.read_picks(&id, 1)),
        "Submitted: wanted none of these."
    );
    // Wanting something takes the None back.
    store
        .set_picks(
            &id,
            1,
            0,
            TopicPicks {
                none: true,
                ..wanted(&["Search"])
            },
        )
        .expect("wanted over none");
    assert!(!store.read_picks(&id, 1).topic(0).none);

    // A change to what's wanted takes back the Submit; a comment doesn't.
    store.submit(&id, 1, false).expect("submit");
    assert_eq!(state(&store).status(), "Decided");
    store
        .set_picks(
            &id,
            1,
            0,
            TopicPicks {
                comments: [("Search".to_string(), "Just titles.".to_string())].into(),
                ..wanted(&["Search"])
            },
        )
        .expect("comment");
    assert!(state(&store).submitted_at.is_some());
    store
        .set_picks(&id, 1, 0, wanted(&["Search", "Sharing"]))
        .expect("one more");
    assert!(state(&store).submitted_at.is_none());

    // A pick-any topic takes no pick, and only its variants.
    let pick = TopicPicks {
        pick: Some("Export".to_string()),
        ..TopicPicks::default()
    };
    assert!(store.set_picks(&id, 1, 0, pick).is_err());
    assert!(store.set_picks(&id, 1, 0, wanted(&["Nothing"])).is_err());
}

#[test]
fn a_pick_one_topic_takes_no_wanted_and_a_pick_any_topic_no_today() {
    let temp = tempfile::tempdir().expect("tempdir");
    let mut store = ArtifactStore::load_for_test(temp.path());
    let (id, _) = store
        .publish_now(design(None, &[("Three tiers", "", b"a")]))
        .expect("publish");
    assert!(
        store
            .set_picks(&id, 1, 0, wanted(&["Three tiers"]))
            .is_err()
    );
    let none = TopicPicks {
        none: true,
        ..TopicPicks::default()
    };
    assert!(store.set_picks(&id, 1, 0, none).is_err());

    let mut with_today = features(None, &["Export"]);
    if let Content::Design { design, .. } = &mut with_today.content {
        design.topics[0].today = Some(DesignVariant {
            name: "Today's".to_string(),
            ..DesignVariant::default()
        });
    }
    assert!(store.publish_now(with_today).is_err());
    // Words alone is for a pick-any topic only.
    let mut plain = features(None, &["Export"]);
    if let Content::Design { design, .. } = &mut plain.content {
        design.topics[0].multi = false;
    }
    assert!(store.publish_now(plain).is_err());
}

#[test]
fn what_is_wanted_carries_over_to_the_next_version_by_name() {
    let temp = tempfile::tempdir().expect("tempdir");
    let mut store = ArtifactStore::load_for_test(temp.path());
    let (id, _) = store
        .publish_now(features(None, &["Export", "Search", "Sharing"]))
        .expect("publish");
    store
        .set_picks(
            &id,
            1,
            0,
            TopicPicks {
                comments: [("Search".to_string(), "Titles only.".to_string())].into(),
                ..wanted(&["Export", "Search"])
            },
        )
        .expect("wanted");
    store.submit(&id, 1, false).expect("submit");

    // v2: Search is gone and Comments is new.
    store
        .publish_now(features(
            Some(id.clone()),
            &["Export", "Sharing", "Comments"],
        ))
        .expect("v2");
    let picks = store.read_picks(&id, 2);
    assert_eq!(picks.topic(0).wanted, ["Export".to_string()]);
    assert_eq!(picks.dropped, ["B. Search".to_string()]);
    assert_eq!(picks.carried_from, Some(1));
    assert_eq!(picks.submitted_at, None);
    assert!(
        picks.topic(0).comments.is_empty(),
        "Search took its comment"
    );

    // Said as a pick-one topic, it's a new question: the comments are all that stay.
    let mut single = features(Some(id.clone()), &["Export", "Sharing"]);
    if let Content::Design { design, .. } = &mut single.content {
        design.topics[0].multi = false;
        for variant in &mut design.topics[0].variants {
            variant.picture = Some(format!("{}.png", variant.name));
        }
    }
    if let Content::Design { files, .. } = &mut single.content {
        *files = vec![
            ("Export.png".to_string(), b"a".to_vec()),
            ("Sharing.png".to_string(), b"b".to_vec()),
        ];
    }
    store.publish_now(single).expect("v3");
    let picks = store.read_picks(&id, 3);
    assert!(picks.topic(0).wanted.is_empty());
    assert_eq!(picks.topic(0).pick, None);
}

#[test]
fn the_agent_reads_what_is_wanted_in_a_pick_any_topic() {
    let design = Design {
        topics: vec![DesignTopic {
            title: "Features to build".to_string(),
            multi: true,
            variants: vec![
                DesignVariant {
                    name: "Export".to_string(),
                    description: "As CSV.".to_string(),
                    ..DesignVariant::default()
                },
                DesignVariant {
                    name: "Search".to_string(),
                    ..DesignVariant::default()
                },
                DesignVariant {
                    name: "Sharing".to_string(),
                    ..DesignVariant::default()
                },
            ],
            recommended: Some("Search".to_string()),
            ..DesignTopic::default()
        }],
        ..Design::default()
    };
    let picks = DesignPicks {
        topics: vec![wanted(&["Export", "Search"])],
        ..DesignPicks::default()
    };
    assert_eq!(
        design_text("Features", 1, "storefront", &design, &picks),
        "# Features, v1: 1 of 1 decided, not submitted\n\
         From storefront. The user's picks and comments so far.\n\
         \n\
         ## 1. Features to build (pick any): A. Export, B. Search\n\
         \n\
         **A. Export (wanted):** As CSV.\n\
         \n\
         **B. Search (wanted, recommended)**\n\
         \n\
         **C. Sharing**\n"
    );
    assert_eq!(submit_summary(&design, &picks), "Submitted: wanted A, B.");
    assert_eq!(
        submit_summary(&design, &DesignPicks::default()),
        "Submitted with nothing marked."
    );
}
