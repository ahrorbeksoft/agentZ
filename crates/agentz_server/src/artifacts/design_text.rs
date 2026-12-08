//! A design told in words: its card's state, the text an agent reads with the user's picks,
//! and the message Submit sends.

use agentz_protocol::artifacts::{
    Design, DesignPicks, DesignState, DesignTopic, DesignVariant, TODAY, TopicPicks,
};

pub(crate) fn design_state(design: &Design, picks: &DesignPicks) -> DesignState {
    let first = design.topics.first();
    DesignState {
        topics: design.topics.len() as u32,
        variants: first.map_or(0, |topic| topic.variants.len() as u32),
        decided: picks.decided(design),
        submitted_at: picks.submitted_at,
        pick: match design.topics.as_slice() {
            [topic] if topic.multi => topic.answer(&picks.topic(0), true),
            [topic] => picks.topic(0).pick.map(|pick| topic.short_label(&pick)),
            _ => None,
        },
        pictures: first
            .map(|topic| {
                topic
                    .variants
                    .iter()
                    .filter_map(|variant| variant.picture.clone())
                    .take(4)
                    .collect()
            })
            .unwrap_or_default(),
    }
}

/// A design as the agent reads it (topic 24 B), like a design round's README and
/// `decisions.md` together: whether it's submitted, the intro, then a heading per topic with
/// the pick by letter and name, the topic's description, and every variant, today's first,
/// with its words, its files by name, whether it's picked, an Also, wanted or recommended,
/// and its comment. An agent reading another thread's design learns what the pick was up
/// against.
pub(crate) fn design_text(
    title: &str,
    version: u32,
    place: &str,
    design: &Design,
    picks: &DesignPicks,
) -> String {
    let total = design.topics.len();
    let decided = picks.decided(design);
    let state = if picks.submitted_at.is_some() {
        "submitted".to_string()
    } else {
        "not submitted".to_string()
    };
    let mut text = format!("# {title}, v{version}: {decided} of {total} decided, {state}\n");
    text.push_str(&format!("From {place}. "));
    text.push_str(if picks.submitted_at.is_some() {
        "The user submitted these picks and comments.\n"
    } else {
        "The user's picks and comments so far.\n"
    });
    if !design.intro.is_empty() {
        text.push_str(&format!("\n{}\n", design.intro));
    }
    for (index, topic) in design.topics.iter().enumerate() {
        let topic_picks = picks.topic(index);
        text.push('\n');
        let heading = topic
            .answer(&topic_picks, false)
            .unwrap_or_else(|| "not decided".to_string());
        // Untagged variants of a pick-any topic are the ones the user doesn't want.
        let kind = if topic.multi { " (pick any)" } else { "" };
        text.push_str(&format!(
            "## {}. {}{kind}: {heading}\n",
            index + 1,
            topic.title
        ));
        if !topic.description.is_empty() {
            text.push_str(&format!("{}\n", topic.description));
        }
        let today = topic.today.iter().map(|today| (TODAY, today));
        let variants = topic
            .variants
            .iter()
            .map(|variant| (variant.name.as_str(), variant));
        for (key, variant) in today.chain(variants) {
            text.push('\n');
            variant_text(&mut text, topic, key, variant, &topic_picks);
        }
    }
    text
}

/// A variant in [`design_text`]: "**B. Compare table (picked, recommended):** Its words.",
/// then its Good, Cost, files and comment.
fn variant_text(
    text: &mut String,
    topic: &DesignTopic,
    key: &str,
    variant: &DesignVariant,
    picks: &TopicPicks,
) {
    let mut tags = Vec::new();
    if key == TODAY {
        tags.push("today's");
    }
    if picks.pick.as_deref() == Some(key) {
        tags.push("picked");
    }
    if picks.also.iter().any(|also| also == key) {
        tags.push("also");
    }
    if picks.wanted.iter().any(|wanted| wanted == key) {
        tags.push("wanted");
    }
    if key != TODAY && topic.recommended.as_deref() == Some(key) {
        tags.push("recommended");
    }
    let mut label = if key == TODAY {
        variant.name.clone()
    } else {
        topic.label(key)
    };
    if !tags.is_empty() {
        label.push_str(&format!(" ({})", tags.join(", ")));
    }
    if variant.description.is_empty() {
        text.push_str(&format!("**{label}**\n"));
    } else {
        text.push_str(&format!("**{label}:** {}\n", variant.description));
    }
    if !variant.good.is_empty() {
        text.push_str(&format!("- Good: {}\n", variant.good));
    }
    if !variant.cost.is_empty() {
        text.push_str(&format!("- Cost: {}\n", variant.cost));
    }
    let files: Vec<String> = [
        (&variant.picture, "picture"),
        (&variant.page, "page"),
        (&variant.phone_picture, "phone picture"),
    ]
    .into_iter()
    .filter_map(|(name, what)| Some(format!("{} ({what})", name.as_ref()?)))
    .collect();
    if !files.is_empty() {
        text.push_str(&format!("- Files: {}\n", files.join(", ")));
    }
    if let Some(comment) = picks.comments.get(key) {
        text.push_str(&format!("- The user's comment: {comment}\n"));
    }
}

/// What Submit's message says (topic 17 B): "Submitted: picked B, also C, with 2 comments."
/// ("wanted A, C" for a pick-any topic), or with several topics, each topic's pick by its
/// title.
pub(crate) fn submit_summary(design: &Design, picks: &DesignPicks) -> String {
    let short = |index: usize, topic: &DesignTopic| {
        topic
            .answer(&picks.topic(index), true)
            .unwrap_or_else(|| "not decided".to_string())
    };
    let mut text = match design.topics.as_slice() {
        [topic] if topic.multi => match topic.answer(&picks.topic(0), true) {
            Some(answer) => format!("Submitted: wanted {answer}"),
            None => "Submitted with nothing marked".to_string(),
        },
        [topic] => match topic.answer(&picks.topic(0), true) {
            Some(answer) => format!("Submitted: picked {answer}"),
            None => "Submitted with nothing picked".to_string(),
        },
        topics => {
            let each: Vec<String> = topics
                .iter()
                .enumerate()
                .map(|(index, topic)| format!("{}: {}", topic.title, short(index, topic)))
                .collect();
            format!("Submitted: {}", each.join("; "))
        }
    };
    let comments = picks.comments();
    match comments {
        0 => {}
        1 => text.push_str(", with 1 comment"),
        comments => text.push_str(&format!(", with {comments} comments")),
    }
    text.push('.');
    text
}
