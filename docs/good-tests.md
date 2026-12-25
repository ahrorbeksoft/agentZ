# Good tests

Tests that caught a real mistake in agentZ's own code between November 25 and December 25, 2026: each failed in CI or in an agent's session, and the code was fixed, not the test. Don't delete or weaken one without a test that catches the same mistake.

"Likely" marks one whose failure was tied to the mistake by inference rather than by the record itself.

## agent_thread

| Test | File | What it caught |
| --- | --- | --- |
| `a_first_message_sent_while_connecting_names_its_turns_model` | `src/tests/choices.rs` | A first message sent while the session was connecting recorded no model for its turn. |
| `a_late_answer_doesnt_split_the_reply_to_a_steered_message` | `src/tests/steering.rs` | A late answer to a steered message split the agent's reply in two. |
| `a_steered_message_reaches_a_running_v2_turn_at_once` | `src/tests/steering.rs` | Likely: A reply to a message steered into a running turn could split in two. |

## agentz_client

| Test | File | What it caught |
| --- | --- | --- |
| `a_frame_reads_as_after_what_came_before_it` | `src/agentz_client.rs` | The app dropped its connection every few seconds when a ping was answered within the same millisecond. |

## agentz_server

| Test | File | What it caught |
| --- | --- | --- |
| `finds_and_stops_a_server_a_thread_started` | `src/local_servers.rs` | On Windows, stopping a local server with no window failed with an error. |
| `a_link_secret_works_as_the_code` | `src/network/pairing.rs` | Pairing links whose secret had a dash didn't pair, about one in five. |
| `listening_again_keeps_the_port` | `src/network/tests.rs` | Turning network listening on again could move it to a different port. |
| `the_declared_definitions_fit_the_budget` | `src/server/tools/catalog/definitions.rs` | Descriptions of three new card tools pushed the tool catalog over its size budget. |
| `the_declared_tools_fit_the_budget` | `src/server/tools/definitions.rs` | Added branch-suffix wording pushed the declared tool definitions over their size budget. |
| `the_protocol_lists_every_tool_with_its_title` | `src/server/tools/definitions.rs` | The new background-wait tool was missing from the protocol's list of agentZ tools. |
| `a_thread_doesnt_teach_its_account_the_same_offers_again` | `src/tests/accounts.rs` | A thread repeating the same offered models made its account's model list flip. |
| `a_call_whose_sign_in_ends_on_its_way_is_answered` | `src/tests/mcp_proxy.rs` | An MCP relay call whose sign-in ended on its way closed the agent's connection with no answer. |
| `browsers_open_pages_through_the_listener` | `src/tests/network/pages.rs` | A missing page reset the browser's connection instead of answering with a not-found error. |
| `turned_off_by_the_user_it_stays_off` | `src/tests/network/relay.rs` | Turning the relay off could leave it showing as connected again. |
| `a_continuation_cut_short_again_shows_once` | `src/tests/restarts.rs` | Likely: A continuation cut short by a second restart wasn't sent again. |
| `a_saved_secret_reaches_only_its_file` | `src/tests/secret_requests.rs` | Clients never received the request for a secret, so asking for one timed out. |
| `each_ending_tells_the_agent_what_to_do` | `src/tests/secret_requests.rs` | Clients never received the request for a secret, so asking for one timed out. |
| `fields_pasted_values_and_retries` | `src/tests/secret_requests.rs` | Clients never received the request for a secret, so asking for one timed out. |
| `adopting_a_found_skill_copies_it_once` | `src/tests/skills_found.rs` | Adopting a found skill that was a link failed, saying it wasn't a plain folder. |
| `a_parent_completes_after_its_last_task` | `src/tests/task_results.rs` | A delegated task was reported finished while its agent waited for a permission. |
| `a_task_waiting_on_background_work_ends_once_its_agent_goes_on` | `src/tests/task_waiting.rs` | A delegated task was reported finished while its agent still waited on background work. |
| `a_task_whose_agent_goes_on_by_itself_on_v1_is_told_again` | `src/tests/task_waiting.rs` | A delegated task was reported finished while its agent still waited on background work. |
| `a_task_whose_agent_works_on_after_its_turn_ends_with_that_work` | `src/tests/task_waiting.rs` | A delegated task was reported finished while its agent still waited on background work. |
| `a_task_whose_turn_left_a_tool_call_running_keeps_running` | `src/tests/task_waiting.rs` | A delegated task ended although its turn had left a tool call running. |
| `subthread_permission_requests_block_the_parent` | `src/tests/tasks.rs` | Likely: A subthread blocked on a permission request didn't keep its task running. |
| `a_streamed_turn_goes_in_few_frames` | `src/tests/thread_streaming.rs` | A streamed reply reached clients in hundreds of frames and megabytes instead of a few small ones. |
| `a_kept_thread_stops_its_agent_and_catches_up_when_shown_again` | `src/tests/thread_watching.rs` | A kept thread shown again stayed stuck at Connecting. |
| `cleans_up_a_dictation_with_the_named_cli` | `src/tests/titles.rs` | Likely: Skipping or escaping dictation clean-up updated the composer from inside itself and crashed. |
| `pair_prints_a_code_and_waits_for_the_device` | `tests/binary.rs` | Likely: A device that paired before the pair command began waiting was reported as an expired code. |
| `pair_tailscale_offers_tailnet_address` | `tests/binary.rs` | A device that paired very quickly made the pair command fail, saying the code had expired. |
| `starts_proxies_and_stops` | `tests/binary.rs` | On Windows, the server didn't start detached, and stopping a windowless program failed. |
| `the_launcher_follows_the_server` | `tests/binary.rs` | During a handoff, the old server could close a connection before answering it. |
| `updates_by_handing_off` | `tests/binary.rs` | After an update, the exiting old server deleted the new server's pid file. |
| `a_new_binary_that_doesnt_start_is_replaced_by_the_one_before` | `tests/restart_update.rs` | On Windows, the server failed to start over SSH. |
| `a_turn_the_restart_cut_short_continues` | `tests/restart_update.rs` | On Windows, the server failed to start over SSH. |
| `updates_by_restarting_into_the_new_binary` | `tests/restart_update.rs` | On Windows, the server failed to start over SSH. |
| `a_turn_a_crash_cut_short_is_continued` | `tests/restarts.rs` | Likely: On Windows, the server failed to start. |

## app

| Test | File | What it caught |
| --- | --- | --- |
| `an_image_opens_whole_in_the_viewer` | `src/agent_view/tests/composer_images.rs` | Likely: Opening folded tool output didn't redraw the window. |
| `scrolling_over_a_tool_calls_output_scrolls_only_the_output` | `src/agent_view/tests/conversation.rs` | Opening a fold at the end of a thread pushed the clicked line up. |
| `a_card_of_many_subthreads_keeps_its_start_order` | `src/agent_view/tests/delegation.rs` | Likely: A queued subthread offered a Stop button though it had nothing to stop. |
| `clean_up_replaces_the_words_and_undo_brings_them_back` | `src/agent_view/tests/dictation.rs` | Skipping or escaping dictation clean-up updated the composer from inside itself and crashed. |
| `a_file_chip_shows_its_folder_and_opens_it` | `src/agent_view/tests/file_chips.rs` | A file chip's folder tip stayed on screen after clicking the link. |
| `a_subchats_breadcrumb_goes_back_to_its_parent` | `src/agent_view/tests/header_and_panel.rs` | The slash in a subthread's breadcrumb sat off center between the titles. |
| `a_failure_seen_here_is_not_kept` | `src/agent_view/tests/local_copy.rs` | A failure seen only by the app was kept in a thread's local copy and shown later. |
| `a_kept_thread_waits_for_the_connection` | `src/agent_view/tests/local_copy.rs` | A thread drawn from the local copy showed "couldn't start" while still waiting for the connection. |
| `a_folding_turn_keeps_its_work_until_it_has_shrunk` | `src/agent_view/tests/motion.rs` | A closed tool call collapsed entirely, hiding its row along with its details. |
| `a_tool_calls_details_slide_what_is_under_them` | `src/agent_view/tests/motion.rs` | A closed tool call collapsed entirely, hiding its row along with its details. |
| `reduced_motion_opens_at_once` | `src/agent_view/tests/motion.rs` | Likely: A closed tool call collapsed entirely, hiding its row along with its details. |
| `a_block_drags_to_another_place` | `src/agent_view/tests/panel_blocks.rs` | A panel block couldn't be dragged because its hover-only grip ignored the mouse. |
| `permissions_answer_from_the_keyboard_and_say_what_was_chosen` | `src/agent_view/tests/permissions.rs` | Likely: Opening folded tool output didn't redraw the window. |
| `scrolling_up_fetches_older_entries` | `src/agent_view/tests/thread_window.rs` | Older entries were fetched while the thread was still following its end. |
| `an_opened_command_is_a_terminal_card` | `src/agent_view/tests/tool_calls.rs` | Likely: Opening a command in a thread didn't redraw the window. |
| `long_line_numbers_do_not_wrap` | `src/diff_panel/tests.rs` | Diff line numbers from 10,000 on wrapped into the next column. |
| `a_line_the_file_grew_to_shows` | `src/file_viewer/tests.rs` | A link to a line the file had just grown to landed short. |
| `an_answer_as_quick_as_the_clock_counts` | `src/server_client/liveness.rs` | The app dropped its connection when a ping was answered within the same millisecond. |
| `a_change_is_written` | `src/server_client/local_copy.rs` | The local copy of a machine was never written because saving cancelled itself. |
| `a_route_is_held_or_switched_off_from_its_line` | `src/settings_page/machine_routes/tests.rs` | Likely: Holding or switching off a machine's route didn't apply to that machine. |
| `clean_up_rows_and_try_it` | `src/settings_page/tests/dictation.rs` | Skipping or escaping dictation clean-up updated the composer from inside itself and crashed. |
| `a_draft_made_again_with_another_agent_shows_no_loading` | `src/shell/kept_threads_tests.rs` | Changing a draft's agent made the new-thread view blink away while loading. |
| `a_hidden_threads_last_shell_closes_its_own_tab` | `src/shell/panel_places_tests.rs` | Closing a hidden thread's last shell left its terminal tab behind. |
| `focus_leaves_a_closed_tab` | `src/shell/panel_places_tests.rs` | Opening Changes over a focused file left focus on the hidden file, so shortcuts stopped. |
| `focus_leaves_an_ended_drawer` | `src/shell/panel_places_tests.rs` | Likely: A hidden thread's terminal tab outlived its last shell. |
| `the_selected_tab_is_in_view` | `src/shell/panel_places_tests.rs` | The tab bar didn't scroll to a tab opened or selected past its end. |
| `the_tab_that_takes_a_tabs_place_takes_its_focus` | `src/shell/panel_places_tests.rs` | Pressing ⌘D over a focused file left focus on the file that was no longer shown. |
| `the_terminals_button_follows_the_panels_full_screen` | `src/shell/panel_places_tests.rs` | The Terminal tab's Full Screen button and the header's dot didn't follow the panel. |
| `what_takes_the_focus_is_not_behind_the_panel` | `src/shell/panel_places_tests.rs` | With the panel full screen, ⌘J and Add to Prompt focused the terminal or composer behind it. |
| `a_tab_dropped_in_a_scrolled_bar_goes_where_it_was_aimed` | `src/shell/panel_resize_tests.rs` | A tab dropped in a scrolled tab bar landed in the wrong place. |
| `the_terminals_move_into_a_tab_and_back` | `src/shell/tabbed_panel_tests.rs` | Hiding the panel left focus on the hidden terminal, so pressing ⌘J again failed. |
| `a_drag_ended_with_the_sidebar_away_leaves_nothing_held` | `src/shell/thread_drop_tests.rs` | Likely: A dragged thread stayed held, with its outline left behind, after it left the list. |
| `a_panel_by_the_sidebars_edge_takes_the_thread` | `src/shell/thread_drop_tests.rs` | The sidebar took a dropped thread by pointer height alone, even far outside its edge. |
| `a_tabs_composer_does_not_take_its_own_thread` | `src/shell/thread_drop_tests.rs` | The open thread was offered its own composer as a drop target, which did nothing. |
| `a_thread_dropped_on_the_composer_is_mentioned` | `src/shell/thread_drop_tests.rs` | A thread dropped from the sidebar on a composer was also moved in the sidebar. |
| `a_thread_let_go_over_the_conversation_is_not_archived` | `src/shell/thread_drop_tests.rs` | Letting a thread go over the conversation archived, pinned or reordered it. |
| `the_open_thread_is_offered_no_place_of_its_own` | `src/shell/thread_drop_tests.rs` | The open thread was offered a place beside itself, which did nothing. |
| `a_card_held_out_of_the_sidebar_is_left_where_it_was` | `src/sidebar/drag_tests.rs` | Letting a dragged card go outside the sidebar archived, pinned or reordered its thread. |
| `a_card_let_go_in_place_in_a_scrolled_list_is_not_moved` | `src/sidebar/drag_tests.rs` | In a scrolled list, dropping a card in place reordered or unarchived threads. |
| `a_drag_ends_as_its_thread_leaves_the_list` | `src/sidebar/drag_tests.rs` | A drag stayed held after its thread left the list. |
| `a_drag_whose_release_was_missed_ends` | `src/sidebar/drag_tests.rs` | Likely: A drag whose mouse release was missed never ended. |
| `the_list_does_not_scroll_for_a_card_held_outside` | `src/sidebar/drag_tests.rs` | The sidebar list reacted to a dragged card held outside it. |
| `a_narrow_panes_close_button_stays_in_it` | `src/spaces_view/tests/panes.rs` | Likely: A narrow pane's close button didn't stay inside the pane. |
| `a_new_thread_in_a_pane_works_where_the_pane_is` | `src/spaces_view/tests/panes.rs` | Shortcuts written with the secondary modifier panicked at run time, as GPUI no longer understood them. |
| `closing_asks_first_only_while_something_runs` | `src/spaces_view/tests/panes.rs` | Shortcuts written with the secondary modifier panicked at run time, as GPUI no longer understood them. |
| `panes_are_laid_out_as_their_tree_says` | `src/spaces_view/tests/panes.rs` | Shortcuts written with the secondary modifier panicked at run time, as GPUI no longer understood them. |
| `a_dragged_tab_slides_along_its_bar_and_stays_where_it_is_let_go` | `src/spaces_view/tests/tabs.rs` | Shortcuts written with the secondary modifier panicked at run time, as GPUI no longer understood them. |
| `a_tab_held_at_the_end_of_a_full_bar_scrolls_it` | `src/spaces_view/tests/tabs.rs` | Shortcuts written with the secondary modifier panicked at run time, as GPUI no longer understood them. |
| `a_row_dialog_fits_a_short_window` | `src/stats_view/tests.rs` | A row's details dialog in Stats didn't fit a short window or scroll. |
| `a_tab_leaving_a_group_keeps_the_selected_one` | `src/tabbed_panel.rs` | Likely: Dragging out a tab from before the selected one selected its neighbor. |
| `one_file_is_one_tab` | `src/tabbed_panel.rs` | Likely: A link to an already open file opened a second tab. |
| `opening_a_tab_behind_a_zoomed_group_zooms_out` | `src/tabbed_panel.rs` | Likely: A tab opened behind a zoomed group stayed out of sight. |
| `only_running_shells_come_back` | `src/terminal_drawer/tests.rs` | Likely: A closed shell came back in front of shells still running. |
| `the_next_shell_takes_the_focus` | `src/terminal_drawer/tests.rs` | Likely: Closing a shell left focus on nothing, so shortcuts stopped until a click. |
| `a_failed_hand_off_asks_at_once` | `src/updates/tests.rs` | Likely: The update dialog's rows overflowed their width, breaking the list of what an update reaches. |
| `a_server_not_back_fails_with_retry` | `src/updates/tests.rs` | Likely: The update dialog's rows overflowed their width, breaking the list of what an update reaches. |
| `one_update_lists_what_it_reaches` | `src/updates/tests.rs` | Likely: The update dialog's rows overflowed their width, breaking the list of what an update reaches. |
| `update_moves_this_macs_server_then_restarts` | `src/updates/tests.rs` | Likely: The update dialog's rows overflowed their width, breaking the list of what an update reaches. |

## projects

| Test | File | What it caught |
| --- | --- | --- |
| `runtime_changes_do_not_write_the_state` | `src/tests.rs` | The state file was rewritten on every runtime tick. |
