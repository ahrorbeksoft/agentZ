//! The artifact store's tests: publishing, files, deleting and search, with the helpers that
//! make documents and designs; designs' own are in `tests/designs.rs`.

use agentz_protocol::artifacts::{DesignTopic, DesignVariant, VariantChange};

use super::*;

mod designs;

fn document(title: &str, source: &str) -> Publish {
    Publish {
        id: None,
        title: title.to_string(),
        content: Content::Document {
            source: source.to_string(),
            files: Vec::new(),
        },
        thread_id: ThreadId(1),
        project_id: ProjectId(7),
        agent_id: None,
    }
}

/// A file's name goes into the header it's served with, which a line break in it would
/// end, and the sandbox after it would become the page.
#[test]
fn a_file_name_has_no_path_and_no_line_breaks() {
    assert_eq!(file_name("../notes/a.png").expect("a name"), "a.png");
    let temp = tempfile::tempdir().expect("temp dir");
    let mut store = ArtifactStore::load_for_test(temp.path());
    let mut publish = document("Report", "See the file.");
    publish.content = Content::Document {
        source: "See the file.".into(),
        files: vec![(
            "report\r\n\r\n<svg onload=alert(1)>\r\npreview.html".into(),
            b"X".to_vec(),
        )],
    };
    let error = store.publish_now(publish).expect_err("refused");
    assert!(
        format!("{error:#}").contains("control characters"),
        "{error:#}"
    );
    assert!(file_name("tab\there.txt").is_err());
}

/// Two files under one name would be two downloads of the last one.
#[test]
fn a_version_has_no_two_files_of_one_name() {
    let temp = tempfile::tempdir().expect("temp dir");
    let mut store = ArtifactStore::load_for_test(temp.path());
    let mut publish = document("Report", "See the files.");
    publish.content = Content::Document {
        source: "See the files.".into(),
        files: vec![
            ("results.csv".into(), b"one".to_vec()),
            ("Results.csv".into(), b"two".to_vec()),
        ],
    };
    assert!(store.publish(publish).is_err());
    assert!(store.artifacts().is_empty());
}

fn variant(name: &str, description: &str) -> DesignVariant {
    DesignVariant {
        name: name.to_string(),
        description: description.to_string(),
        picture: Some(format!("{name}.png")),
        ..DesignVariant::default()
    }
}

fn design(id: Option<ArtifactId>, variants: &[(&str, &str, &[u8])]) -> Publish {
    let topic = DesignTopic {
        title: "The plans page".to_string(),
        variants: variants
            .iter()
            .map(|(name, description, _)| variant(name, description))
            .collect(),
        ..DesignTopic::default()
    };
    Publish {
        id,
        title: "Plans page".to_string(),
        content: Content::Design {
            design: Design {
                intro: "Five ways to show the plans.".to_string(),
                topics: vec![topic],
                gone: Vec::new(),
            },
            files: variants
                .iter()
                .map(|(name, _, bytes)| (format!("{name}.png"), bytes.to_vec()))
                .collect(),
        },
        thread_id: ThreadId(1),
        project_id: ProjectId(7),
        agent_id: None,
    }
}

#[test]
fn publishing_keeps_every_version() {
    let temp = tempfile::tempdir().expect("tempdir");
    let mut store = ArtifactStore::load_for_test(temp.path());
    let (id, version) = store
        .publish_now(document("Notes", "# Notes\n\nThe first lines.\n\n## More"))
        .expect("publish");
    assert_eq!(version, 1);
    assert_eq!(
        store.get(&id).expect("artifact").preview,
        "The first lines."
    );
    let (again, version) = store
        .publish_now(Publish {
            id: Some(id.clone()),
            ..document("Notes", "two")
        })
        .expect("republish");
    assert_eq!((again, version), (id.clone(), 2));
    assert_eq!(
        store.read_source(&id, 1).expect("v1"),
        "# Notes\n\nThe first lines.\n\n## More"
    );
    assert_eq!(store.read_source(&id, 2).expect("v2"), "two");

    // A restart loads it.
    let store = ArtifactStore::load_for_test(temp.path());
    let artifact = store.get(&id).expect("artifact after reload");
    assert_eq!(artifact.title, "Notes");
    assert_eq!(artifact.thread_id, Some(ThreadId(1)));
    assert_eq!(store.read_source(&id, 2).expect("v2 after reload"), "two");
}

#[test]
fn files_come_back_and_names_are_safe() {
    let temp = tempfile::tempdir().expect("tempdir");
    let mut store = ArtifactStore::load_for_test(temp.path());
    let (id, _) = store
        .publish_now(Publish {
            content: Content::Document {
                source: "r".to_string(),
                files: vec![("../report.csv".to_string(), b"a,b".to_vec())],
            },
            ..document("Report", "")
        })
        .expect("publish");
    assert_eq!(store.read_file(&id, 1, "report.csv").expect("file"), b"a,b");
    assert!(store.read_file(&id, 1, "../meta.json").is_err());
}

#[test]
fn deleting_removes_the_folder() {
    let temp = tempfile::tempdir().expect("tempdir");
    let mut store = ArtifactStore::load_for_test(temp.path());
    let (id, _) = store
        .publish_now(document("Notes", "one"))
        .expect("publish");
    store.delete(&id).expect("delete");
    assert!(store.get(&id).is_none());
    assert!(!temp.path().join("artifacts").join(&id.0).exists());
}

#[test]
fn search_finds_words_inside() {
    let temp = tempfile::tempdir().expect("tempdir");
    let mut store = ArtifactStore::load_for_test(temp.path());
    let (notes, _) = store
        .publish_now(document(
            "Notes",
            "# Notes\n\nShow the **yearly** price first.",
        ))
        .expect("publish");
    let (plans, _) = store
        .publish_now(design(
            None,
            &[("Compare table", "Monthly and Yearly", b"b")],
        ))
        .expect("design");
    let found = store.search("yearly");
    assert!(found.contains(&(notes, "Show the yearly price first.".to_string())));
    assert!(found.contains(&(plans, "A. Compare table: Monthly and Yearly".to_string())));
    assert!(store.search("nothing like it").is_empty());
}

/// Everything the pages and the agent's answer read right after a publish waited for all its
/// files to be synced to the disk, the server's one task with it.
#[test]
fn a_publish_reads_back_before_its_on_the_disk() {
    let temp = tempfile::tempdir().expect("tempdir");
    let (writes, write_what_is_queued) = ArtifactWrites::held();
    let mut store = ArtifactStore::load_with_writes(temp.path(), writes);
    let id = store
        .publish(design(None, &[("Table", "Rows", b"old")]))
        .expect("publish")
        .id;
    let picks = TopicPicks {
        pick: Some("Table".into()),
        ..TopicPicks::default()
    };
    store.set_picks(&id, 1, 0, picks).expect("picked");
    let version = store
        .publish(design(Some(id.clone()), &[("Table", "Rows", b"new")]))
        .expect("publish again")
        .version;
    assert!(!temp.path().join("artifacts").join(&id.0).exists());
    let topic = &store.read_design(&id, version).expect("the design").topics[0];
    assert_eq!(topic.variants[0].change, Some(VariantChange::Changed));
    assert_eq!(store.read_picks(&id, version).carried_from, Some(1));
    let read_file = |store: &ArtifactStore, version| store.read_file(&id, version, "Table.png");
    assert_eq!(read_file(&store, 1).expect("v1's"), b"old");
    assert_eq!(read_file(&store, 2).expect("v2's"), b"new");
    // A card asks for its small copy the moment it's published.
    let small = store.thumbnail(&id, 2, "Table.png").expect("v2's");
    assert_eq!(small.read().expect("too small to scale"), b"new");

    drop(store);
    write_what_is_queued();
    let store = ArtifactStore::load_for_test(temp.path());
    assert_eq!(store.read_picks(&id, version).carried_from, Some(1));
    assert_eq!(read_file(&store, 2).expect("v2's"), b"new");
}

/// A page that can't be written, as on a full disk, leaves no version listed that opens to
/// nothing, whether it's the artifact's first or a later one, and the next takes its number.
#[test]
fn a_version_that_isnt_written_is_taken_back() {
    let temp = tempfile::tempdir().expect("tempdir");
    let mut store = ArtifactStore::load_for_test(temp.path());
    let (id, _) = store
        .publish_now(document("Notes", "one"))
        .expect("publish");
    let folder = temp.path().join("artifacts").join(&id.0);
    let before = store.get(&id).cloned();
    // A folder in its place is a file that can't be written.
    let in_the_way = folder.join("pages").join("2.md");
    std::fs::create_dir(&in_the_way).expect("a folder");
    let again = |title: &str| Publish {
        id: Some(id.clone()),
        ..document(title, "two")
    };
    // A card that showed it meanwhile had its pictures' small copies made.
    let copies = folder.join("thumbnails").join("2");
    std::fs::create_dir_all(&copies).expect("a folder");
    assert!(store.publish_now(again("Renamed")).is_err());
    assert_eq!(store.get(&id).cloned(), before);
    assert!(
        !copies.exists(),
        "the next version's would be taken for its"
    );
    let reloaded = ArtifactStore::load_for_test(temp.path());
    assert_eq!(reloaded.get(&id).cloned(), before);

    std::fs::remove_dir(&in_the_way).expect("removed");
    let (_, version) = store.publish_now(again("Renamed")).expect("publish");
    assert_eq!(version, 2);
    assert_eq!(store.read_source(&id, 2).expect("its page"), "two");

    std::fs::remove_dir_all(temp.path().join("artifacts")).expect("removed");
    std::fs::write(temp.path().join("artifacts"), "no folder").expect("a file");
    let revision = store.revision();
    assert!(store.publish_now(document("New", "text")).is_err());
    assert_eq!(store.artifacts().len(), 1);
    assert!(store.revision() > revision, "clients hear it's gone");
}

/// What the writer has queued as another server takes over is on the disk for it to read.
#[test]
fn whats_queued_is_written_before_the_writer_stops() {
    let temp = tempfile::tempdir().expect("tempdir");
    let mut writes = ArtifactWrites::start();
    for number in 0..20 {
        writes
            .write(
                temp.path().join("picks"),
                format!("{number}.json"),
                b"{}".to_vec(),
            )
            .expect("queued");
    }
    writes.stop_writing();
    assert!((0..20).all(|number| temp.path().join(format!("picks/{number}.json")).exists()));
}
