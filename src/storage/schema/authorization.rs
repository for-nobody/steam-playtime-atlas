use rusqlite::Connection;
use rusqlite::hooks::{AuthAction, AuthContext, Authorization};

pub(super) fn install(db: &mut Connection, read_only: bool) -> rusqlite::Result<()> {
    // Installed before the store prepares any runtime statements. The build
    // does not enable rusqlite's statement cache.
    db.authorizer(Some(move |context: AuthContext<'_>| {
        if matches!(context.database_name, Some(name) if name != "main") {
            return Authorization::Deny;
        }
        let allowed = match context.action {
            AuthAction::Select | AuthAction::Transaction { .. } => true,
            AuthAction::Read { table_name, .. } => matches!(
                table_name,
                "display_settings"
                    | "interface_settings"
                    | "wallpaper"
                    | "review_batches"
                    | "review_members"
                    | "calendar_segments"
                    | "settings"
                    | "runtime_state"
                    | "games"
                    | "time_points"
                    | "session_values"
                    | "sessions"
                    | "write_requests"
                    | "revisions"
                    | "recovery_suggestions"
                    | "suggestion_decisions"
                    | "app_policy_history"
                    | "open_sessions"
                    | "open_processes"
                    | "source_cursors"
                    | "pending_reviews"
            ),
            AuthAction::Insert { table_name } => {
                !read_only
                    && matches!(
                        table_name,
                        "review_batches"
                            | "review_members"
                            | "calendar_segments"
                            | "games"
                            | "time_points"
                            | "session_values"
                            | "sessions"
                            | "write_requests"
                            | "revisions"
                            | "recovery_suggestions"
                            | "suggestion_decisions"
                            | "app_policy_history"
                            | "open_sessions"
                            | "open_processes"
                            | "source_cursors"
                            | "pending_reviews"
                    )
            }
            AuthAction::Update {
                table_name,
                column_name,
            } => {
                !read_only
                    && matches!(
                        (table_name, column_name),
                        (
                            "runtime_state",
                            "data_version" | "cursor_version" | "generation"
                        ) | ("games", "alias" | "known_name" | "name_source")
                            | (
                                "display_settings",
                                "locale" | "guide" | "boundary" | "blur" | "opacity"
                            )
                            | ("wallpaper", "image")
                            | (
                                "interface_settings",
                                "ask"
                                    | "hint_seen"
                                    | "theme"
                                    | "accent"
                                    | "glow"
                                    | "shield"
                                    | "motion"
                                    | "parallax"
                            )
                            | ("settings", "prefer_tray" | "launch_at_login")
                            | (
                                "open_sessions",
                                "state" | "start_point" | "end_candidate" | "last_reliable_point"
                            )
                            | (
                                "source_cursors",
                                "generation"
                                    | "volume_id"
                                    | "file_id"
                                    | "byte_offset"
                                    | "next_line"
                                    | "last_length"
                                    | "boundary_version"
                                    | "first_digest"
                                    | "last_digest"
                                    | "waiting_first"
                                    | "waiting_last"
                                    | "review_until"
                                    | "review_reason"
                            )
                    )
            }
            // Historical points are still protected by foreign-key RESTRICT.
            AuthAction::Delete { table_name } => {
                !read_only
                    && matches!(
                        table_name,
                        "open_sessions" | "open_processes" | "time_points"
                    )
            }
            AuthAction::Function { function_name } => matches!(
                function_name,
                "abs"
                    | "char"
                    | "coalesce"
                    | "count"
                    | "date"
                    | "hex"
                    | "instr"
                    | "length"
                    | "max"
                    | "nullif"
                    | "typeof"
            ),
            AuthAction::Pragma {
                pragma_name,
                pragma_value: None,
            } => matches!(
                pragma_name,
                "application_id" | "user_version" | "foreign_keys" | "recursive_triggers"
            ),
            _ => false,
        };
        if allowed {
            Authorization::Allow
        } else {
            Authorization::Deny
        }
    }))
}
