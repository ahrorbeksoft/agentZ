//! Tests that the layout cache's buffers don't stay sized for one large frame.

use super::*;
use crate::{NoopTextSystem, Result, TextRun, TextSystem, WindowTextSystem};

#[test]
fn layout_buffers_shrink_to_recent_demand_after_a_spike() -> Result<()> {
    let system = WindowTextSystem::new(Arc::new(TextSystem::new(Arc::new(NoopTextSystem::new()))));
    let runs = [TextRun {
        len: 4,
        ..Default::default()
    }];
    for count in [8192, 128, 128, 128] {
        for index in 0..count {
            let text = format!("{index:04}");
            system.layout_line(&text, px(14.), &runs, None);
            system.shape_text(text.into(), px(14.), &runs, Some(px(24.)), None)?;
        }
        system.finish_frame();
    }
    let state = system.line_layout_cache.state.borrow();
    for frame in [&state.current_frame, &state.previous_frame] {
        let capacities = [
            frame.lines.capacity(),
            frame.wrapped_lines.capacity(),
            frame.used_lines.capacity(),
            frame.used_wrapped_lines.capacity(),
        ];
        assert!(
            capacities
                .iter()
                .all(|capacity| (128..=1024).contains(capacity)),
            "{capacities:?}"
        );
    }
    Ok(())
}
