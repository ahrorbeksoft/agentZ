echo "== tests"; cargo test -p app -- shell:: spaces_view:: terminal_drawer panel_layouts agent_view::tests::panel_card agent_view::tests::header_and_panel agent_view::tests::new_thread window_decorations 2>&1 | grep -E "^error|FAILED|panicked|test result" -A6
echo "== clippy"; cargo clippy -p app --all-targets 2>&1 | grep -vE "^ *(Compiling|Checking)" | tail -30
