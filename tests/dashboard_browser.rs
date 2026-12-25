//! Browser tests of the dashboard pages. Each page runs its own checks in the
//! browser and sets `data-result`. These tests start headless Chromium with
//! `--dump-dom` and read the result from the dumped DOM.
//!
//! Set `DASHBOARD_BROWSER` to the browser executable. Without it, the tests
//! look for Chrome or Edge in the usual install folders and on `PATH`. When no
//! browser is found, the tests fail. They are never skipped.
//!
//! The static server below repeats the policy of `xtask/src/dashboard_serve.rs`
//! (docs/contracts/management-api-v1.md §1.11, docs/conventions/frontend.md
//! §1.2). Keep the two in sync.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use vnc_relay_testkit::browser_port;

/// Same policy string as `xtask/src/dashboard_serve.rs` (frontend.md §1.2, Q37).
const CSP: &str = "default-src 'self'; frame-ancestors 'none'";
const WIDTHS: [u32; 7] = [1440, 1280, 1024, 1023, 768, 390, 320];
/// Headless Chromium's inner width is about 22 px below `--window-size`, so the 1440 entry above still shows the card
/// layout of the session tables. This width shows their table layout.
const TABLE_LAYOUT_WIDTH: u32 = 1600;
const LANGS: [&str; 2] = ["ko", "en"];
const RUN_LIMIT: Duration = Duration::from_secs(60);
/// Browsers that run at once. Each run's `RUN_LIMIT` clock includes Chromium's
/// startup, which slows past the limit when every test starts its own browser.
const MAX_BROWSERS: usize = 4;
const IO_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_HEAD: usize = 8 * 1024;

// Chrome comes first: Edge's launcher can exit before it writes the DOM dump.
const ABSOLUTE_BROWSERS: [&str; 4] = [
    r"C:\Program Files\Google\Chrome\Application\chrome.exe",
    r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
    r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
    r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
];
const PATH_BROWSERS: [&str; 5] = [
    "google-chrome",
    "chromium",
    "chromium-browser",
    "msedge",
    "microsoft-edge",
];

/// Shown when no browser is found. The tests fail with this message.
const MISSING_BROWSER: &str = concat!(
    "Chromium is required for the dashboard browser tests. ",
    "Install Edge or Chrome, or set DASHBOARD_BROWSER to the browser executable.",
);

/// Makes temp folder names unique across the runs of this test process.
static RUN_COUNTER: AtomicUsize = AtomicUsize::new(0);

#[test]
fn dashboard_components_pass_in_browser() {
    check_page("/tests/components.html");
}

#[test]
fn dashboard_preview_pass_in_browser() {
    check_page("/preview/index.html");
}

/// spec: dashboard.md:DASH-017 partial
#[test]
fn login_signs_in_with_correct_credentials_in_browser() {
    check_login_case("dash-017");
}

/// spec: dashboard.md:DASH-018 partial
#[test]
fn login_refuses_empty_and_wrong_input_in_browser() {
    check_login_case("dash-018");
}

/// spec: dashboard.md:DASH-024 partial
#[test]
fn login_picks_the_language_from_browser_preferences_in_browser() {
    check_login_case("dash-024");
}

/// spec: dashboard.md:DASH-025 partial
#[test]
fn login_keeps_the_chosen_language_and_account_name_in_browser() {
    check_login_case("dash-025");
}

/// spec: dashboard.md:DASH-027 partial
#[test]
fn login_shows_the_request_failed_notice_in_browser() {
    check_login_case("dash-027");
}

/// spec: dashboard.md:DASH-001 partial
#[test]
fn operations_shows_the_overview_in_browser() {
    check_localized_case("/tests/operations.html", "dash-001");
}

/// spec: dashboard.md:DASH-002 partial
#[test]
fn operations_shows_empty_lists_as_empty_not_error_in_browser() {
    check_localized_case("/tests/operations.html", "dash-002");
}

/// spec: dashboard.md:DASH-003 partial
#[test]
fn operations_shows_failure_and_keeps_stale_data_in_browser() {
    check_localized_case("/tests/operations.html", "dash-003");
}

/// spec: dashboard.md:DASH-004 partial
#[test]
fn operations_refresh_recovers_after_failure_in_browser() {
    check_localized_case("/tests/operations.html", "dash-004");
}

/// spec: dashboard.md:DASH-005 partial
#[test]
fn operations_limits_one_query_per_list_and_drops_late_responses_in_browser() {
    check_localized_case("/tests/operations.html", "dash-005");
}

/// spec: dashboard.md:DASH-008 partial
#[test]
fn operations_sends_expired_session_to_sign_in_in_browser() {
    check_localized_case("/tests/operations.html", "dash-008");
}

/// spec: dashboard.md:DASH-016 partial
#[test]
fn operations_shows_state_change_on_next_poll_in_browser() {
    check_localized_case("/tests/operations.html", "dash-016");
}

/// spec: dashboard.md:DASH-019 partial
#[test]
fn login_shows_the_unconfirmed_sign_out_notice_in_browser() {
    check_localized_case("/tests/login.html", "dash-019");
}

/// spec: dashboard.md:DASH-019 partial
#[test]
fn operations_sign_out_goes_to_sign_in_in_browser() {
    check_localized_case("/tests/operations.html", "dash-019");
}

/// spec: dashboard.md:DASH-020 partial
#[test]
fn operations_shows_closed_session_causes_in_browser() {
    check_localized_case("/tests/operations.html", "dash-020");
}

/// spec: dashboard.md:DASH-021 partial
#[test]
fn operations_shows_unknown_usage_as_unavailable_in_browser() {
    check_localized_case("/tests/operations.html", "dash-021");
}

/// spec: dashboard.md:DASH-022 partial
#[test]
fn operations_polls_at_the_configured_interval_in_browser() {
    check_localized_case("/tests/operations.html", "dash-022");
}

/// spec: dashboard.md:DASH-024 partial
#[test]
fn operations_follows_the_browser_language_in_browser() {
    check_localized_case("/tests/operations.html", "dash-024");
}

/// spec: dashboard.md:DASH-025 partial
#[test]
fn operations_keeps_the_chosen_language_in_browser() {
    check_localized_case("/tests/operations.html", "dash-025");
}

/// spec: dashboard.md:DASH-006 partial
#[test]
fn session_shows_the_facts_and_terminate_action_in_browser() {
    check_localized_case("/tests/session.html", "dash-006");
}

/// spec: dashboard.md:DASH-006 partial
/// spec: dashboard.md:DASH-028 partial
/// spec: dashboard.md:DASH-039 partial
/// spec: dashboard.md:DASH-052 partial
/// spec: dashboard.md:DASH-053 partial
#[test]
fn router_opens_session_detail_from_the_list_in_browser() {
    check_localized_case("/tests/router.html", "dash-006");
}

/// spec: dashboard.md:DASH-025 partial
#[test]
fn router_keeps_the_chosen_language_across_screens_in_browser() {
    check_runs(&[("/tests/router.html?case=dash-025".to_owned(), 1280)]);
}

/// spec: dashboard.md:DASH-007 partial
#[test]
fn session_gone_before_or_during_refresh_shows_not_found_in_browser() {
    check_localized_case("/tests/session.html", "dash-007");
}

/// spec: dashboard.md:DASH-009 partial
/// spec: dashboard.md:DASH-015 partial
#[test]
fn session_cancel_sends_no_request_and_restores_focus_in_browser() {
    check_localized_case("/tests/session.html", "dash-009");
}

/// spec: dashboard.md:DASH-010 partial
#[test]
fn session_blocks_duplicate_terminate_and_shows_not_found_in_browser() {
    check_localized_case("/tests/session.html", "dash-010");
}

/// spec: dashboard.md:DASH-011 partial
#[test]
fn session_gone_before_or_after_confirm_shows_not_found_in_browser() {
    check_localized_case("/tests/session.html", "dash-011");
}

/// spec: dashboard.md:DASH-012 partial
#[test]
fn session_failed_terminate_is_not_complete_in_browser() {
    check_localized_case("/tests/session.html", "dash-012");
}

/// spec: dashboard.md:DASH-013 partial
#[test]
fn session_unknown_terminate_is_not_resent_in_browser() {
    check_localized_case("/tests/session.html", "dash-013");
}

/// spec: dashboard.md:DASH-014 partial
#[test]
fn session_direct_entry_without_session_goes_to_sign_in_in_browser() {
    check_localized_case("/tests/session.html", "dash-014");
}

/// spec: dashboard.md:DASH-026 partial
#[test]
fn session_invalid_id_sends_no_request_in_browser() {
    check_localized_case("/tests/session.html", "dash-026");
}

/// spec: dashboard.md:DASH-016 partial
#[test]
fn session_shows_state_change_on_next_poll_in_browser() {
    check_localized_case("/tests/session.html", "dash-016");
}

/// spec: dashboard.md:DASH-019 partial
#[test]
fn session_sign_out_removes_data_or_shows_unconfirmed_in_browser() {
    check_localized_case("/tests/session.html", "dash-019");
}

/// spec: dashboard.md:DASH-022 partial
#[test]
fn session_polls_at_configured_interval_without_overlap_in_browser() {
    check_localized_case("/tests/session.html", "dash-022");
}

/// spec: dashboard.md:DASH-024 partial
#[test]
fn session_follows_the_browser_language_in_browser() {
    check_localized_case("/tests/session.html", "dash-024");
}

/// spec: dashboard.md:DASH-025 partial
#[test]
fn session_keeps_the_chosen_language_in_browser() {
    check_localized_case("/tests/session.html", "dash-025");
}

/// spec: dashboard.md:DASH-028 partial
#[test]
fn settings_navigation_and_protected_entry_in_browser() {
    check_localized_case("/tests/settings.html", "dash-028");
}

/// spec: dashboard.md:DASH-029 partial
#[test]
fn settings_shows_all_effective_keys_values_and_reload_metadata_in_browser() {
    check_localized_case("/tests/settings.html", "dash-029");
}

/// spec: dashboard.md:DASH-030 partial
#[test]
fn settings_shows_current_and_pending_files_without_polling_in_browser() {
    check_localized_case("/tests/settings.html", "dash-030");
}

/// spec: dashboard.md:DASH-031 partial
#[test]
fn settings_restart_required_blocks_editing_in_browser() {
    check_localized_case("/tests/settings.html", "dash-031");
}

/// spec: dashboard.md:DASH-032 partial
#[test]
fn settings_localizes_invalid_file_diagnostics_and_distinguishes_unreadable_in_browser() {
    check_localized_case("/tests/settings.html", "dash-032");
}

/// spec: dashboard.md:DASH-033 partial
#[test]
fn settings_distinguishes_absent_reload_history_and_unknown_history_values_in_browser() {
    check_localized_case("/tests/settings.html", "dash-033");
}

/// spec: dashboard.md:DASH-034 partial
#[test]
fn settings_disabled_editing_keeps_view_and_blocks_direct_edit_in_browser() {
    check_localized_case("/tests/settings.html", "dash-034");
}

/// spec: dashboard.md:DASH-035 partial
#[test]
fn settings_inputs_include_only_enabled_editable_keys_in_browser() {
    check_localized_case("/tests/settings.html", "dash-035");
}

/// spec: dashboard.md:DASH-036 partial
#[test]
fn settings_rejects_invalid_numbers_lists_and_ticket_strings_and_preserves_boolean_inputs_in_browser()
 {
    check_localized_case("/tests/settings.html", "dash-036");
}

/// spec: dashboard.md:DASH-037 partial
#[test]
fn settings_review_shows_typed_changes_and_key_specific_warnings_in_browser() {
    check_localized_case("/tests/settings.html", "dash-037");
}

/// spec: dashboard.md:DASH-038 partial
#[test]
fn settings_review_cancel_and_escape_preserve_input_and_restore_focus_in_browser() {
    check_localized_case("/tests/settings.html", "dash-038");
}

/// spec: dashboard.md:DASH-039 partial
#[test]
fn settings_applies_once_with_revision_csrf_and_actual_applied_count_in_browser() {
    check_localized_case("/tests/settings.html", "dash-039");
}

/// spec: dashboard.md:DASH-040 partial
#[test]
fn settings_localizes_all_validation_diagnostics_and_selects_original_line_in_browser() {
    check_localized_case("/tests/settings.html", "dash-040");
}

/// spec: dashboard.md:DASH-041 partial
#[test]
fn settings_conflict_retains_input_without_resubmission_in_browser() {
    check_localized_case("/tests/settings.html", "dash-041");
}

/// spec: dashboard.md:DASH-042 partial
#[test]
fn settings_conflict_reload_replaces_revision_and_ignores_stale_result_in_browser() {
    check_localized_case("/tests/settings.html", "dash-042");
}

/// spec: dashboard.md:DASH-043 partial
#[test]
fn settings_patch_rejections_remove_editing_and_localize_diagnostics_in_browser() {
    check_localized_case("/tests/settings.html", "dash-043");
}

/// spec: dashboard.md:DASH-044 partial
#[test]
fn settings_write_failure_retains_input_and_does_not_claim_success_in_browser() {
    check_localized_case("/tests/settings.html", "dash-044");
}

/// spec: dashboard.md:DASH-045 partial
#[test]
fn settings_write_failure_recovers_only_after_explicit_review_and_retry_in_browser() {
    check_localized_case("/tests/settings.html", "dash-045");
}

/// spec: dashboard.md:DASH-046 partial
#[test]
fn settings_timeout_lost_unknown_and_invalid_outcomes_are_not_resent_in_browser() {
    check_localized_case("/tests/settings.html", "dash-046");
}

/// spec: dashboard.md:DASH-047 partial
#[test]
fn settings_unknown_apply_recovers_through_explicit_view_get_in_browser() {
    check_localized_case("/tests/settings.html", "dash-047");
}

/// spec: dashboard.md:DASH-048 partial
#[test]
fn settings_failed_queries_distinguish_loading_empty_and_stale_data_in_browser() {
    check_localized_case("/tests/settings.html", "dash-048");
}

/// spec: dashboard.md:DASH-049 partial
#[test]
fn settings_explicit_reload_recovers_files_queries_and_csrf_token_in_browser() {
    check_localized_case("/tests/settings.html", "dash-049");
}

/// spec: dashboard.md:DASH-050 partial
#[test]
fn settings_preserves_drafts_and_errors_across_languages_and_accessible_dialog_in_browser() {
    check_localized_case("/tests/settings.html", "dash-050");
}

/// spec: dashboard.md:DASH-051 partial
#[test]
fn settings_expiry_and_logout_clear_protected_data_and_ignore_late_results_in_browser() {
    check_localized_case("/tests/settings.html", "dash-051");
}

/// spec: dashboard.md:DASH-052 partial
#[test]
fn settings_noop_skips_patch_and_empty_applied_reports_zero_in_browser() {
    check_localized_case("/tests/settings.html", "dash-052");
}

/// spec: dashboard.md:DASH-053 partial
#[test]
fn settings_cancel_discards_drafts_and_dispose_ignores_late_requests_in_browser() {
    check_localized_case("/tests/settings.html", "dash-053");
}
/// spec: dashboard.md:DASH-062 partial
#[test]
fn operations_and_session_show_forwarded_and_target_transports_in_browser() {
    check_localized_case("/tests/operations.html", "dash-062");
    check_localized_case("/tests/session.html", "dash-062");
}

/// spec: dashboard.md:DASH-065
#[test]
fn operations_waiting_rows_show_transport_and_peer_addresses_in_browser() {
    check_localized_case("/tests/operations.html", "dash-065");
}

/// spec: dashboard.md:DASH-066
#[test]
fn operations_closed_rows_show_times_addresses_and_open_session_logs_in_browser() {
    check_localized_case("/tests/operations.html", "dash-066");
    check_localized_case("/tests/router.html", "dash-066");
}

/// spec: dashboard.md:DASH-001 partial
/// spec: dashboard.md:DASH-020 partial
/// spec: dashboard.md:DASH-066 partial
#[test]
fn operations_shows_the_session_tables_in_table_layout_in_browser() {
    for case in ["dash-001", "dash-020", "dash-066"] {
        check_localized_case_at("/tests/operations.html", case, &[TABLE_LAYOUT_WIDTH]);
    }
}

/// spec: dashboard.md:DASH-067
#[test]
fn automatic_polls_under_one_second_keep_the_status_marks_in_browser() {
    let mut runs = Vec::new();
    for (page, case) in [
        ("operations", "dash-067"),
        ("operations", "dash-067-slow"),
        ("session", "dash-067"),
        ("logs", "dash-067"),
        ("logs", "dash-067-refresh"),
    ] {
        for lang in LANGS {
            for width in [1280, 390] {
                runs.push((format!("/tests/{page}.html?case={case}&lang={lang}"), width));
            }
        }
    }
    check_runs(&runs);
}

/// spec: dashboard.md:DASH-028 partial
#[test]
fn router_navigates_between_five_menu_items_in_browser() {
    check_localized_case("/tests/router.html", "dash-028");
    check_localized_case("/tests/metrics.html", "dash-028");
    check_localized_case("/tests/sources.html", "dash-028");
}

/// spec: dashboard.md:DASH-054 partial
#[test]
fn logs_shows_initial_loading_newest_first_and_expand_details_in_browser() {
    check_localized_case("/tests/logs.html", "dash-054");
}

/// spec: dashboard.md:DASH-055 partial
#[test]
fn logs_filters_by_level_and_event_in_browser() {
    check_localized_case("/tests/logs.html", "dash-055");
}

/// spec: dashboard.md:DASH-056 partial
#[test]
fn logs_searches_values_and_validates_scalar_length_in_browser() {
    check_localized_case("/tests/logs.html", "dash-056");
}

/// spec: dashboard.md:DASH-057 partial
#[test]
fn logs_polls_incrementally_pauses_and_notices_gaps_in_browser() {
    check_localized_case("/tests/logs.html", "dash-057");
}

/// spec: dashboard.md:DASH-057 partial
#[test]
fn logs_drops_a_caught_up_restart_and_ends_a_poll_under_steady_events_in_browser() {
    check_localized_case_at("/tests/logs.html", "dash-057-cursor", &[1280, 390]);
}

/// spec: dashboard.md:DASH-058 partial
#[test]
fn logs_loads_older_pages_with_before_in_browser() {
    check_localized_case("/tests/logs.html", "dash-058");
}

/// spec: dashboard.md:DASH-059 partial
#[test]
fn logs_filters_by_session_id_and_rejects_invalid_id_in_browser() {
    check_localized_case("/tests/logs.html", "dash-059");
}

/// spec: dashboard.md:DASH-060 partial
#[test]
fn logs_downloads_json_lines_in_browser() {
    check_localized_case("/tests/logs.html", "dash-060");
}

/// spec: dashboard.md:DASH-061 partial
#[test]
fn logs_handles_retention_off_empty_results_and_errors_in_browser() {
    check_localized_case("/tests/logs.html", "dash-061");
}

/// spec: dashboard.md:DASH-063 partial
#[test]
fn logs_supports_keyboard_aria_and_language_change_in_browser() {
    check_localized_case("/tests/logs.html", "dash-063");
}

/// spec: dashboard.md:DASH-068 partial
#[test]
fn metrics_opens_from_the_menu_and_stops_polling_after_leaving_in_browser() {
    check_localized_case_at("/tests/router.html", "dash-068", &[1280, 390]);
    check_localized_case_at("/tests/metrics.html", "dash-068", &[1280, 390]);
}

/// spec: dashboard.md:DASH-069 partial
#[test]
fn metrics_shows_the_eight_key_indicators_from_the_response_in_browser() {
    check_localized_case("/tests/metrics.html", "dash-069");
}

/// spec: dashboard.md:DASH-070 partial
#[test]
fn metrics_draws_five_trend_charts_and_merges_new_points_in_browser() {
    check_localized_case("/tests/metrics.html", "dash-070");
}

/// spec: dashboard.md:DASH-071 partial
#[test]
fn metrics_shows_distribution_cause_tables_and_process_values_in_browser() {
    check_localized_case("/tests/metrics.html", "dash-071");
}

/// spec: dashboard.md:DASH-071 partial
#[test]
fn metrics_draws_the_smallest_bars_at_the_two_pixel_minimum_in_browser() {
    check_localized_case("/tests/metrics.html", "bars");
}

/// spec: dashboard.md:DASH-070 partial
#[test]
fn metrics_chart_axis_top_follows_the_design_rule_in_browser() {
    check_localized_case_at("/tests/metrics.html", "axis", &[1280, 390]);
}

/// spec: dashboard.md:DASH-072 partial
#[test]
fn metrics_shows_collecting_and_unavailable_values_without_zeros_in_browser() {
    check_localized_case("/tests/metrics.html", "dash-072");
}

/// spec: dashboard.md:DASH-073 partial
#[test]
fn metrics_shows_failures_and_keeps_the_last_values_in_browser() {
    check_localized_case_at("/tests/metrics.html", "dash-073", &[1280, 390]);
}

/// spec: dashboard.md:DASH-074 partial
#[test]
fn metrics_refresh_and_automatic_polls_recover_after_failure_in_browser() {
    check_localized_case_at("/tests/metrics.html", "dash-074", &[1280, 390]);
}

/// spec: dashboard.md:DASH-075 partial
#[test]
fn metrics_stops_automatic_polls_after_400_or_405_until_refresh_succeeds_in_browser() {
    check_localized_case_at("/tests/metrics.html", "dash-075", &[1280, 390]);
}

/// spec: dashboard.md:DASH-076 partial
#[test]
fn metrics_removes_its_data_and_goes_to_login_on_401_in_browser() {
    check_localized_case_at("/tests/metrics.html", "dash-076", &[1280, 390]);
}

/// spec: dashboard.md:DASH-077 partial
#[test]
fn metrics_shows_updating_only_after_one_second_and_never_overlaps_requests_in_browser() {
    check_localized_case_at("/tests/metrics.html", "dash-077", &[1280, 390]);
    check_localized_case_at("/tests/metrics.html", "dash-077-more", &[1280, 390]);
}

/// spec: dashboard.md:DASH-078 partial
#[test]
fn metrics_fits_every_width_and_keeps_charts_and_tables_accessible_in_browser() {
    check_localized_case_at("/tests/metrics.html", "dash-078", &[1280, 390, 320]);
}

/// spec: dashboard.md:DASH-079 partial
#[test]
fn metrics_changes_language_without_requesting_again_in_browser() {
    check_localized_case_at("/tests/metrics.html", "dash-079", &[1280, 390]);
}

/// spec: dashboard.md:DASH-080 partial
#[test]
fn metrics_switches_the_trend_period_and_drops_answers_of_the_earlier_period_in_browser() {
    check_localized_case_at("/tests/metrics.html", "dash-080", &[1280, 390]);
}

/// spec: dashboard.md:DASH-081 partial
#[test]
fn metrics_draws_the_last_24_hours_from_one_minute_points_in_browser() {
    check_localized_case_at("/tests/metrics.html", "dash-081", &[1280, 390]);
}

/// spec: dashboard.md:DASH-082 partial
#[test]
fn sources_opens_from_the_menu_and_stops_polling_after_leaving_in_browser() {
    check_localized_case_at("/tests/router.html", "dash-082", &[1280, 390]);
    check_localized_case_at("/tests/sources.html", "dash-082", &[1280, 390]);
}

/// spec: dashboard.md:DASH-083 partial
#[test]
fn sources_shows_totals_tables_counts_and_the_storage_notice_in_browser() {
    check_localized_case_at("/tests/sources.html", "dash-083", &[1280, 390]);
}

/// spec: dashboard.md:DASH-084 partial
#[test]
fn sources_links_public_addresses_and_asns_to_ipinfo_in_browser() {
    check_localized_case("/tests/sources.html", "dash-084");
}

/// spec: dashboard.md:DASH-085 partial
#[test]
fn sources_shows_database_states_causes_and_attributions_in_browser() {
    check_localized_case_at("/tests/sources.html", "dash-085", &[1280, 390]);
}

/// spec: dashboard.md:DASH-086 partial
#[test]
fn sources_shows_loading_failures_empty_results_and_recovery_in_browser() {
    check_localized_case_at("/tests/sources.html", "dash-086", &[1280, 390]);
    check_localized_case_at("/tests/sources.html", "dash-086-more", &[1280, 390]);
    check_localized_case_at("/tests/sources.html", "dash-086-rejected", &[1280, 390]);
    check_localized_case_at("/tests/sources.html", "dash-086-busy", &[1280, 390]);
}

/// spec: dashboard.md:DASH-087 partial
#[test]
fn sources_switches_the_period_and_changes_language_without_requesting_again_in_browser() {
    check_localized_case_at("/tests/sources.html", "dash-087", &[1280, 390]);
    check_localized_case_at("/tests/sources.html", "dash-087-language", &[1280, 390]);
}

/// spec: dashboard.md:DASH-088 partial
#[test]
fn sources_fits_every_width_and_keeps_tables_links_and_status_accessible_in_browser() {
    check_localized_case_at("/tests/sources.html", "dash-088", &[1280, 1024, 390, 320]);
}

/// spec: dashboard.md:DASH-089 partial
#[test]
fn sources_block_dialog_sends_one_patch_and_queries_again_in_browser() {
    check_localized_case_at("/tests/sources.html", "dash-089", &[1280, 390]);
}

/// spec: dashboard.md:DASH-090 partial
#[test]
fn sources_unblock_range_local_edit_off_and_error_states_in_browser() {
    check_localized_case_at("/tests/sources.html", "dash-090", &[1280, 390]);
    check_localized_case_at("/tests/sources.html", "dash-090-errors", &[1280, 390]);
}

/// spec: dashboard.md:DASH-091 partial
#[test]
fn settings_deny_list_input_confirmation_warning_and_diagnostics_in_browser() {
    check_localized_case("/tests/settings.html", "dash-091");
}

/// spec: dashboard.md:DASH-064
#[test]
fn every_screen_localizes_safe_help_links_without_requesting_the_help_site_in_browser() {
    let mut runs = Vec::new();
    for page in [
        "operations",
        "session",
        "login",
        "settings",
        "logs",
        "metrics",
        "sources",
    ] {
        for lang in LANGS {
            for width in [1280, 390] {
                runs.push((
                    format!("/tests/{page}.html?case=dash-064&lang={lang}"),
                    width,
                ));
            }
        }
    }
    check_runs(&runs);
}

/// Runs one page at every width and language, then reports all failing runs at once.
fn check_page(page: &str) {
    let mut runs = Vec::new();
    for lang in LANGS {
        for width in WIDTHS {
            runs.push((format!("{page}?lang={lang}"), width));
        }
    }
    check_runs(&runs);
}

/// Runs one sign-in page scenario, `/tests/login.html?case=…`, at every width.
fn check_login_case(case: &str) {
    let runs: Vec<(String, u32)> = WIDTHS
        .iter()
        .map(|width| (format!("/tests/login.html?case={case}"), *width))
        .collect();
    check_runs(&runs);
}

/// Runs one scenario page, `{page}?case=…&lang=…`, in every language at every width.
fn check_localized_case(page: &str, case: &str) {
    let mut runs = Vec::new();
    for lang in LANGS {
        for width in WIDTHS {
            runs.push((format!("{page}?case={case}&lang={lang}"), width));
        }
    }
    check_runs(&runs);
}

/// Like `check_localized_case`, at the given widths only. Scenarios that wait for several poll periods use two or
/// three widths, as DASH-067 does.
fn check_localized_case_at(page: &str, case: &str, widths: &[u32]) {
    let mut runs = Vec::new();
    for lang in LANGS {
        for width in widths {
            runs.push((format!("{page}?case={case}&lang={lang}"), *width));
        }
    }
    check_runs(&runs);
}

/// Runs each (page path with query, width) pair in headless Chromium, then reports
/// all failing runs at once.
fn check_runs(runs: &[(String, u32)]) {
    let browser = match find_browser() {
        Ok(browser) => browser,
        Err(message) => panic!("{message}"),
    };
    let port = start_server();
    let mut failures = Vec::new();
    for (path, width) in runs {
        let url = format!("http://127.0.0.1:{port}{path}");
        let label = format!("{path} width={width}");
        match dump_dom(&browser, &url, *width) {
            Ok(dom) if dom.contains("data-result=\"pass\"") => {}
            Ok(dom) => failures.push(describe(&label, &dom)),
            Err(message) => failures.push(format!("{label}: {message}")),
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} browser runs failed:\n{}",
        failures.len(),
        runs.len(),
        failures.join("\n")
    );
}

/// Finds the browser: `DASHBOARD_BROWSER`, then the usual Edge and Chrome
/// install paths, then `PATH`.
fn find_browser() -> Result<PathBuf, String> {
    if let Some(value) = std::env::var_os("DASHBOARD_BROWSER") {
        let path = PathBuf::from(value);
        return if path.is_file() {
            Ok(path)
        } else {
            Err(format!(
                "DASHBOARD_BROWSER does not point to a file: {}",
                path.display()
            ))
        };
    }
    for candidate in ABSOLUTE_BROWSERS {
        let path = PathBuf::from(candidate);
        if path.is_file() {
            return Ok(path);
        }
    }
    for name in PATH_BROWSERS {
        if let Some(path) = on_path(name) {
            return Ok(path);
        }
    }
    Err(MISSING_BROWSER.to_string())
}

/// Finds `name` (or `name.exe`) in a `PATH` folder.
fn on_path(name: &str) -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    std::env::split_paths(&paths)
        .flat_map(|dir| [dir.join(name), dir.join(format!("{name}.exe"))])
        .find(|candidate| candidate.is_file())
}

/// Runs headless Chromium once and returns the DOM it dumps.
fn dump_dom(browser: &Path, url: &str, width: u32) -> Result<String, String> {
    let run = RUN_COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir =
        std::env::temp_dir().join(format!("vr-dashboard-browser-{}-{run}", std::process::id()));
    fs::create_dir_all(&dir)
        .map_err(|error| format!("cannot create {}: {error}", dir.display()))?;
    let dom_path = dir.join("dom.html");
    let result = run_chromium(browser, url, width, &dir, &dom_path);
    // Best effort: the browser may still hold files for a moment after exit.
    let _ = fs::remove_dir_all(&dir);
    result
}

static BROWSERS_RUNNING: Mutex<usize> = Mutex::new(0);
static BROWSER_EXITED: Condvar = Condvar::new();

/// One of the `MAX_BROWSERS` slots, held until the browser has exited.
struct BrowserSlot;

impl BrowserSlot {
    /// Waits until a slot is free, then takes it.
    fn acquire() -> Self {
        let mut running = BROWSERS_RUNNING
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        while *running >= MAX_BROWSERS {
            running = BROWSER_EXITED
                .wait(running)
                .unwrap_or_else(PoisonError::into_inner);
        }
        *running += 1;
        BrowserSlot
    }
}

impl Drop for BrowserSlot {
    fn drop(&mut self) {
        *BROWSERS_RUNNING
            .lock()
            .unwrap_or_else(PoisonError::into_inner) -= 1;
        BROWSER_EXITED.notify_one();
    }
}

/// Starts the browser and waits up to `RUN_LIMIT`. The DOM goes to a file, not a
/// pipe, so a full pipe cannot block the wait loop.
fn run_chromium(
    browser: &Path,
    url: &str,
    width: u32,
    dir: &Path,
    dom_path: &Path,
) -> Result<String, String> {
    let _slot = BrowserSlot::acquire();
    let dom_file = File::create(dom_path)
        .map_err(|error| format!("cannot create {}: {error}", dom_path.display()))?;
    let mut child = Command::new(browser)
        .args([
            "--headless",
            "--disable-gpu",
            "--no-first-run",
            "--no-default-browser-check",
            browser_port::KEEP_LOCAL_PORTS,
        ])
        .arg(format!("--user-data-dir={}", dir.join("profile").display()))
        .arg(format!("--window-size={width},900"))
        .args(["--virtual-time-budget=10000", "--dump-dom", url])
        .stdin(Stdio::null())
        .stdout(Stdio::from(dom_file))
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("cannot start {}: {error}", browser.display()))?;
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if started.elapsed() < RUN_LIMIT => thread::sleep(Duration::from_millis(100)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "browser did not exit within {} s",
                    RUN_LIMIT.as_secs()
                ));
            }
            Err(error) => return Err(format!("cannot wait for browser: {error}")),
        }
    }
    let bytes = fs::read(dom_path).map_err(|error| format!("cannot read DOM dump: {error}"))?;
    if bytes.is_empty() {
        return Err(format!("{} wrote no DOM dump", browser.display()));
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// One line for a failing run: the result and failure ids the page reported.
fn describe(label: &str, dom: &str) -> String {
    let result = attribute(dom, "data-result").unwrap_or_else(|| "missing".to_string());
    let failures = attribute(dom, "data-failures").unwrap_or_default();
    let csp = attribute(dom, "data-csp-violations")
        .map(|count| format!(" data-csp-violations={count}"))
        .unwrap_or_default();
    format!("{label}: data-result={result} data-failures=\"{failures}\"{csp}")
}

/// Value of the first `name="…"` attribute in the dumped DOM.
fn attribute(dom: &str, name: &str) -> Option<String> {
    let needle = format!(" {name}=\"");
    let start = dom.find(needle.as_str())? + needle.len();
    let end = dom[start..].find('"')? + start;
    Some(dom[start..end].to_string())
}

/// Starts the static server on a free loopback port. It runs until the test process exits.
fn start_server() -> u16 {
    let dashboard = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("web")
        .join("dashboard");
    let Ok(root) = fs::canonicalize(&dashboard) else {
        panic!("cannot open {}", dashboard.display());
    };
    let listener = browser_port::bind();
    let Ok(addr) = listener.local_addr() else {
        panic!("cannot read the bound address");
    };
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let root = root.clone();
            thread::spawn(move || {
                let _ = serve_connection(stream, &root);
            });
        }
    });
    addr.port()
}

/// Handles one connection: read the request, write one response, close.
fn serve_connection(mut stream: TcpStream, root: &Path) -> io::Result<()> {
    stream.set_read_timeout(Some(IO_TIMEOUT))?;
    stream.set_write_timeout(Some(IO_TIMEOUT))?;
    let Some(head) = read_head(&mut stream)? else {
        return write_reply(&mut stream, "400 Bad Request", &[], &[], false);
    };
    let Some((method, target)) = request_line(&head) else {
        return write_reply(&mut stream, "400 Bad Request", &[], &[], false);
    };
    if method != "GET" && method != "HEAD" {
        let allow = [("Allow", "GET, HEAD")];
        return write_reply(&mut stream, "405 Method Not Allowed", &allow, &[], false);
    }
    let path = target.split(['?', '#']).next().unwrap_or_default();
    if path == "/" {
        let location = [("Location", "/preview/index.html")];
        return write_reply(&mut stream, "302 Found", &location, &[], false);
    }
    let file = match resolve(root, path) {
        Ok(file) => file,
        Err(status) => return write_reply(&mut stream, status, &[], &[], false),
    };
    let (Some(kind), Ok(body)) = (content_type(&file), fs::read(&file)) else {
        return write_reply(&mut stream, "404 Not Found", &[], &[], false);
    };
    let kind = [("Content-Type", kind)];
    write_reply(&mut stream, "200 OK", &kind, &body, method == "GET")
}

/// Reads up to the blank line that ends the head. `None` when the head is too
/// long or the client closes first.
fn read_head(stream: &mut TcpStream) -> io::Result<Option<Vec<u8>>> {
    let mut head = Vec::new();
    let mut chunk = [0_u8; 1024];
    loop {
        if head.windows(4).any(|window| window == b"\r\n\r\n") {
            return Ok(Some(head));
        }
        if head.len() >= MAX_HEAD {
            return Ok(None);
        }
        let want = chunk.len().min(MAX_HEAD - head.len());
        let read = stream.read(&mut chunk[..want])?;
        if read == 0 {
            return Ok(None);
        }
        head.extend_from_slice(&chunk[..read]);
    }
}

/// Method and raw request target. `None` when the request line is malformed.
fn request_line(head: &[u8]) -> Option<(&str, &str)> {
    let end = head.windows(2).position(|pair| pair == b"\r\n")?;
    let line = std::str::from_utf8(&head[..end]).ok()?;
    let mut parts = line.split(' ');
    let (method, target, version) = (parts.next()?, parts.next()?, parts.next()?);
    let well_formed = parts.next().is_none()
        && !method.is_empty()
        && target.starts_with('/')
        && version.starts_with("HTTP/1.");
    well_formed.then_some((method, target))
}

/// Maps a request path to a file under `root`. `Err` carries the status line:
/// 400 for a forbidden sequence, 404 for anything missing or outside the root.
fn resolve(root: &Path, raw: &str) -> Result<PathBuf, &'static str> {
    let decoded = percent_decode(raw).ok_or("400 Bad Request")?;
    if decoded.contains("..") || decoded.contains(['\\', '\0', ':']) {
        return Err("400 Bad Request");
    }
    let mut path = root.to_path_buf();
    for part in decoded.split('/').filter(|part| !part.is_empty()) {
        path.push(part);
    }
    let found = fs::canonicalize(&path).map_err(|_| "404 Not Found")?;
    let file = if found.is_dir() {
        fs::canonicalize(found.join("index.html")).map_err(|_| "404 Not Found")?
    } else {
        found
    };
    if file.starts_with(root) && file.is_file() {
        Ok(file)
    } else {
        Err("404 Not Found")
    }
}

/// Decodes `%XX` escapes. `None` for a broken escape or bytes that are not UTF-8.
fn percent_decode(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let high = hex_value(*bytes.get(index + 1)?)?;
            let low = hex_value(*bytes.get(index + 2)?)?;
            out.push(high * 16 + low);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn hex_value(byte: u8) -> Option<u8> {
    (byte as char).to_digit(16).map(|digit| digit as u8)
}

/// Content type of the extensions the dashboard serves. Other files are not served.
fn content_type(path: &Path) -> Option<&'static str> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    match extension.as_str() {
        "html" => Some("text/html; charset=utf-8"),
        "css" => Some("text/css; charset=utf-8"),
        "js" => Some("text/javascript; charset=utf-8"),
        "svg" => Some("image/svg+xml"),
        "woff2" => Some("font/woff2"),
        _ => None,
    }
}

/// Writes one response with the common headers. A HEAD response keeps the
/// `Content-Length` of the body but sends no body.
fn write_reply(
    stream: &mut TcpStream,
    status: &str,
    extra: &[(&str, &str)],
    body: &[u8],
    send_body: bool,
) -> io::Result<()> {
    let mut head = format!("HTTP/1.1 {status}\r\n");
    for (name, value) in extra {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str(&format!(
        "Content-Security-Policy: {CSP}\r\n\
         X-Content-Type-Options: nosniff\r\n\
         Cache-Control: no-store\r\n\
         Referrer-Policy: no-referrer\r\n\
         Content-Length: {}\r\n\
         Connection: close\r\n\r\n",
        body.len()
    ));
    stream.write_all(head.as_bytes())?;
    if send_body {
        stream.write_all(body)?;
    }
    stream.flush()
}
