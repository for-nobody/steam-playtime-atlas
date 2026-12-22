-- object table settings
CREATE TABLE settings (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    prefer_tray INTEGER NOT NULL CHECK (prefer_tray IN (0, 1)),
    launch_at_login INTEGER NOT NULL CHECK (launch_at_login IN (0, 1))
) STRICT;

-- object table runtime_state
CREATE TABLE runtime_state (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    device_id BLOB NOT NULL UNIQUE CHECK (length(device_id) = 16),
    data_version INTEGER NOT NULL CHECK (data_version >= 0),
    cursor_format INTEGER NOT NULL CHECK (cursor_format BETWEEN 1 AND 4294967295),
    cursor_version BLOB NOT NULL CHECK (length(cursor_version) = 8),
    generation BLOB NOT NULL CHECK (length(generation) = 8)
) STRICT;

-- object table games
CREATE TABLE games (
    app_id BLOB PRIMARY KEY CHECK (length(app_id) = 9 AND (
        app_id BETWEEN X'000000000000000001' AND X'0000000000FFFFFFFF'
        OR app_id BETWEEN X'010000000100000000' AND X'01FFFFFFFFFFFFFFFF'
        OR app_id BETWEEN X'028000000000000000' AND X'02FFFFFFFFFFFFFFFF'
    )),
    known_name TEXT CHECK (length(CAST(known_name AS BLOB)) BETWEEN 1 AND 4096
        AND instr(known_name, char(0)) = 0),
    name_source INTEGER CHECK (name_source IN (1, 2, 3)),
    alias TEXT CHECK (length(CAST(alias AS BLOB)) BETWEEN 1 AND 4096 AND instr(alias, char(0)) = 0),
    CHECK ((known_name IS NULL) = (name_source IS NULL))
) STRICT, WITHOUT ROWID;

-- object table time_points
CREATE TABLE time_points (
    point_id INTEGER PRIMARY KEY CHECK (point_id > 0),
    local_date TEXT CHECK (length(local_date) = 10 AND date(local_date, '+0 days') IS local_date
        AND local_date BETWEEN '0001-01-01' AND '9999-12-31'),
    local_micros INTEGER CHECK (local_micros BETWEEN 0 AND 86399999999),
    utc_micros INTEGER CHECK (utc_micros BETWEEN -62135596800000000 AND 253402300799999999),
    offset_minutes INTEGER CHECK (offset_minutes BETWEEN -1439 AND 1439),
    zone_kind INTEGER CHECK (zone_kind IN (1, 2)),
    zone_name TEXT CHECK (length(CAST(zone_name AS BLOB)) BETWEEN 1 AND 255 AND instr(zone_name, char(0)) = 0),
    daylight INTEGER CHECK (daylight IN (0, 1)),
    precision INTEGER NOT NULL CHECK (precision IN (1, 2, 3)),
    source INTEGER NOT NULL CHECK (source BETWEEN 0 AND 4),
    CHECK ((local_date IS NULL) = (local_micros IS NULL)),
    CHECK (local_date IS NOT NULL OR utc_micros IS NOT NULL),
    CHECK ((zone_kind IS NULL) = (zone_name IS NULL)),
    CHECK (precision = 3 OR (COALESCE(local_micros, 0) % CASE precision WHEN 1 THEN 1000000 ELSE 1000 END = 0
        AND COALESCE(utc_micros, 0) % CASE precision WHEN 1 THEN 1000000 ELSE 1000 END = 0))
) STRICT;

-- object table session_values
CREATE TABLE session_values (
    value_id INTEGER PRIMARY KEY CHECK (value_id > 0),
    start_point INTEGER REFERENCES time_points(point_id) ON DELETE RESTRICT,
    end_point INTEGER REFERENCES time_points(point_id) ON DELETE RESTRICT,
    last_reliable_point INTEGER REFERENCES time_points(point_id) ON DELETE RESTRICT,
    completeness INTEGER NOT NULL CHECK (completeness IN (1, 2, 3, 4)),
    end_reason INTEGER NOT NULL CHECK (end_reason BETWEEN 0 AND 5),
    reason_confidence INTEGER NOT NULL CHECK (reason_confidence BETWEEN 0 AND 2),
    excluded INTEGER NOT NULL CHECK (excluded IN (0, 1)),
    CHECK ((end_reason = 0) = (reason_confidence = 0)),
    CHECK (CASE completeness
        WHEN 1 THEN start_point IS NOT NULL AND end_point IS NOT NULL
        WHEN 2 THEN start_point IS NULL AND end_point IS NOT NULL
        WHEN 3 THEN start_point IS NOT NULL AND end_point IS NULL
        WHEN 4 THEN start_point IS NOT NULL OR end_point IS NOT NULL
    END)
) STRICT;

-- object table sessions
CREATE TABLE sessions (
    history_seq INTEGER PRIMARY KEY CHECK (history_seq > 0),
    session_id BLOB NOT NULL UNIQUE CHECK (length(session_id) = 16),
    device_id BLOB NOT NULL REFERENCES runtime_state(device_id) ON DELETE RESTRICT,
    app_id BLOB NOT NULL REFERENCES games(app_id) ON DELETE RESTRICT,
    account_id BLOB CHECK (length(account_id) = 16),
    original_value INTEGER NOT NULL REFERENCES session_values(value_id) ON DELETE RESTRICT,
    dedup_key BLOB NOT NULL UNIQUE CHECK (length(dedup_key) = 32),
    archived_utc_micros INTEGER NOT NULL CHECK (archived_utc_micros BETWEEN -62135596800000000 AND 253402300799999999)
) STRICT;

-- object table write_requests
CREATE TABLE write_requests (
    request_id BLOB PRIMARY KEY CHECK (length(request_id) = 16),
    request_kind INTEGER NOT NULL CHECK (request_kind BETWEEN 1 AND 5),
    content_digest BLOB NOT NULL CHECK (length(content_digest) = 32),
    result_data_version INTEGER NOT NULL CHECK (result_data_version >= 0)
) STRICT, WITHOUT ROWID;

-- object table revisions
CREATE TABLE revisions (
    session_id BLOB NOT NULL REFERENCES sessions(session_id) ON DELETE RESTRICT,
    revision_no INTEGER NOT NULL CHECK (revision_no >= 1),
    parent_no INTEGER,
    request_id BLOB NOT NULL UNIQUE REFERENCES write_requests(request_id) ON DELETE RESTRICT,
    operation INTEGER NOT NULL CHECK (operation BETWEEN 1 AND 5),
    before_value INTEGER NOT NULL REFERENCES session_values(value_id) ON DELETE RESTRICT,
    after_value INTEGER NOT NULL REFERENCES session_values(value_id) ON DELETE RESTRICT,
    modified_utc_micros INTEGER NOT NULL CHECK (modified_utc_micros BETWEEN -62135596800000000 AND 253402300799999999),
    reason TEXT CHECK (length(CAST(reason AS BLOB)) <= 4096 AND instr(reason, char(0)) = 0),
    PRIMARY KEY (session_id, revision_no),
    UNIQUE (session_id, parent_no),
    FOREIGN KEY (session_id, parent_no) REFERENCES revisions(session_id, revision_no) ON DELETE RESTRICT,
    CHECK ((revision_no = 1 AND parent_no IS NULL)
        OR (revision_no > 1 AND parent_no IS NOT NULL AND parent_no = revision_no - 1))
) STRICT, WITHOUT ROWID;

-- object table recovery_suggestions
CREATE TABLE recovery_suggestions (
    suggestion_id BLOB PRIMARY KEY CHECK (length(suggestion_id) = 16),
    session_id BLOB NOT NULL REFERENCES sessions(session_id) ON DELETE RESTRICT,
    basis_revision_no INTEGER,
    candidate_value INTEGER NOT NULL REFERENCES session_values(value_id) ON DELETE RESTRICT,
    rule_version INTEGER NOT NULL CHECK (rule_version BETWEEN 1 AND 4294967295),
    evidence_key BLOB NOT NULL CHECK (length(evidence_key) = 32),
    UNIQUE (suggestion_id, session_id),
    UNIQUE (session_id, evidence_key),
    FOREIGN KEY (session_id, basis_revision_no) REFERENCES revisions(session_id, revision_no) ON DELETE RESTRICT
) STRICT, WITHOUT ROWID;

-- object table suggestion_decisions
CREATE TABLE suggestion_decisions (
    suggestion_id BLOB NOT NULL,
    session_id BLOB NOT NULL,
    decision_no INTEGER NOT NULL CHECK (decision_no >= 1),
    action INTEGER NOT NULL CHECK (action IN (1, 2)),
    revision_no INTEGER,
    request_id BLOB NOT NULL UNIQUE REFERENCES write_requests(request_id) ON DELETE RESTRICT,
    decided_utc_micros INTEGER NOT NULL CHECK (decided_utc_micros BETWEEN -62135596800000000 AND 253402300799999999),
    PRIMARY KEY (suggestion_id, decision_no),
    FOREIGN KEY (suggestion_id, session_id) REFERENCES recovery_suggestions(suggestion_id, session_id) ON DELETE RESTRICT,
    FOREIGN KEY (session_id, revision_no) REFERENCES revisions(session_id, revision_no) ON DELETE RESTRICT,
    CHECK ((action = 1) = (revision_no IS NOT NULL))
) STRICT, WITHOUT ROWID;

-- object table app_policy_history
CREATE TABLE app_policy_history (
    app_id BLOB NOT NULL REFERENCES games(app_id) ON DELETE RESTRICT,
    version INTEGER NOT NULL CHECK (version >= 1),
    request_id BLOB NOT NULL UNIQUE REFERENCES write_requests(request_id) ON DELETE RESTRICT,
    before_excluded INTEGER NOT NULL CHECK (before_excluded IN (0, 1)),
    after_excluded INTEGER NOT NULL CHECK (after_excluded IN (0, 1)),
    modified_utc_micros INTEGER NOT NULL CHECK (modified_utc_micros BETWEEN -62135596800000000 AND 253402300799999999),
    reason TEXT CHECK (length(CAST(reason AS BLOB)) <= 4096 AND instr(reason, char(0)) = 0),
    PRIMARY KEY (app_id, version),
    CHECK (before_excluded <> after_excluded)
) STRICT, WITHOUT ROWID;

-- object table open_sessions
CREATE TABLE open_sessions (
    open_id BLOB PRIMARY KEY CHECK (length(open_id) = 16),
    app_id BLOB NOT NULL REFERENCES games(app_id) ON DELETE RESTRICT,
    account_id BLOB CHECK (length(account_id) = 16),
    state INTEGER NOT NULL CHECK (state IN (1, 2)),
    start_point INTEGER REFERENCES time_points(point_id) ON DELETE RESTRICT,
    end_candidate INTEGER REFERENCES time_points(point_id) ON DELETE RESTRICT,
    last_reliable_point INTEGER REFERENCES time_points(point_id) ON DELETE RESTRICT
) STRICT, WITHOUT ROWID;

-- object table open_processes
CREATE TABLE open_processes (
    open_id BLOB NOT NULL REFERENCES open_sessions(open_id) ON DELETE RESTRICT,
    pid INTEGER NOT NULL CHECK (pid BETWEEN 1 AND 4294967295),
    instance_no BLOB NOT NULL CHECK (length(instance_no) = 8),
    created_utc_micros INTEGER CHECK (created_utc_micros BETWEEN -62135596800000000 AND 253402300799999999),
    PRIMARY KEY (open_id, pid, instance_no)
) STRICT, WITHOUT ROWID;

-- object table source_cursors
CREATE TABLE source_cursors (
    role INTEGER PRIMARY KEY CHECK (role IN (0, 1)),
    generation BLOB NOT NULL CHECK (length(generation) = 8 AND generation > X'0000000000000000'),
    volume_id BLOB NOT NULL CHECK (length(volume_id) = 8),
    file_id BLOB NOT NULL CHECK (length(file_id) = 16),
    byte_offset BLOB NOT NULL CHECK (length(byte_offset) = 8),
    next_line BLOB NOT NULL CHECK (length(next_line) = 8 AND next_line >= X'0000000000000001'),
    last_length BLOB NOT NULL CHECK (length(last_length) = 8),
    boundary_version INTEGER NOT NULL CHECK (boundary_version BETWEEN 1 AND 255),
    first_digest BLOB NOT NULL CHECK (length(first_digest) = 32),
    last_digest BLOB NOT NULL CHECK (length(last_digest) = 32),
    waiting_first BLOB CHECK (length(waiting_first) = 32),
    waiting_last BLOB CHECK (length(waiting_last) = 32),
    review_until BLOB NOT NULL CHECK (length(review_until) = 8),
    review_reason INTEGER NOT NULL CHECK (review_reason IN (1, 2)),
    CHECK (byte_offset <= last_length),
    CHECK ((byte_offset = X'0000000000000000') = (next_line = X'0000000000000001')),
    CHECK ((waiting_first IS NULL) = (waiting_last IS NULL))
) STRICT;

-- object table pending_reviews
CREATE TABLE pending_reviews (
    review_id BLOB PRIMARY KEY CHECK (length(review_id) = 16),
    generation BLOB NOT NULL CHECK (length(generation) = 8 AND generation > X'0000000000000000'),
    review_reason INTEGER NOT NULL CHECK (review_reason IN (1, 2, 3)),
    byte_from BLOB NOT NULL CHECK (length(byte_from) = 8),
    byte_to BLOB NOT NULL CHECK (length(byte_to) = 8),
    app_id BLOB REFERENCES games(app_id) ON DELETE RESTRICT,
    session_id BLOB REFERENCES sessions(session_id) ON DELETE RESTRICT,
    first_known_point INTEGER REFERENCES time_points(point_id) ON DELETE RESTRICT,
    last_known_point INTEGER REFERENCES time_points(point_id) ON DELETE RESTRICT,
    CHECK (byte_from < byte_to)
) STRICT, WITHOUT ROWID;

-- object index sessions_by_app
CREATE INDEX sessions_by_app ON sessions(app_id, history_seq);

-- object index open_sessions_by_app
CREATE INDEX open_sessions_by_app ON open_sessions(app_id, state);

-- object index pending_reviews_by_generation
CREATE INDEX pending_reviews_by_generation ON pending_reviews(generation, byte_from);

-- object trigger time_points_no_update
CREATE TRIGGER time_points_no_update BEFORE UPDATE ON time_points
BEGIN SELECT RAISE(ABORT, 'immutable time point'); END;

-- object trigger session_values_no_update
CREATE TRIGGER session_values_no_update BEFORE UPDATE ON session_values
BEGIN SELECT RAISE(ABORT, 'immutable session value'); END;

-- object trigger session_values_chronology
CREATE TRIGGER session_values_chronology BEFORE INSERT ON session_values
WHEN NEW.completeness = 1
    AND (SELECT utc_micros FROM time_points WHERE point_id = NEW.start_point)
        > (SELECT utc_micros FROM time_points WHERE point_id = NEW.end_point)
BEGIN SELECT RAISE(ABORT, 'conflicting endpoint order'); END;

-- object trigger sessions_no_update
CREATE TRIGGER sessions_no_update BEFORE UPDATE ON sessions
BEGIN SELECT RAISE(ABORT, 'append only'); END;

-- object trigger sessions_no_delete
CREATE TRIGGER sessions_no_delete BEFORE DELETE ON sessions
BEGIN SELECT RAISE(ABORT, 'append only'); END;

-- object trigger revisions_no_update
CREATE TRIGGER revisions_no_update BEFORE UPDATE ON revisions
BEGIN SELECT RAISE(ABORT, 'append only'); END;

-- object trigger revisions_no_delete
CREATE TRIGGER revisions_no_delete BEFORE DELETE ON revisions
BEGIN SELECT RAISE(ABORT, 'append only'); END;

-- object trigger recovery_suggestions_no_update
CREATE TRIGGER recovery_suggestions_no_update BEFORE UPDATE ON recovery_suggestions
BEGIN SELECT RAISE(ABORT, 'append only'); END;

-- object trigger recovery_suggestions_no_delete
CREATE TRIGGER recovery_suggestions_no_delete BEFORE DELETE ON recovery_suggestions
BEGIN SELECT RAISE(ABORT, 'append only'); END;

-- object trigger suggestion_decisions_no_update
CREATE TRIGGER suggestion_decisions_no_update BEFORE UPDATE ON suggestion_decisions
BEGIN SELECT RAISE(ABORT, 'append only'); END;

-- object trigger suggestion_decisions_no_delete
CREATE TRIGGER suggestion_decisions_no_delete BEFORE DELETE ON suggestion_decisions
BEGIN SELECT RAISE(ABORT, 'append only'); END;

-- object trigger app_policy_history_no_update
CREATE TRIGGER app_policy_history_no_update BEFORE UPDATE ON app_policy_history
BEGIN SELECT RAISE(ABORT, 'append only'); END;

-- object trigger app_policy_history_no_delete
CREATE TRIGGER app_policy_history_no_delete BEFORE DELETE ON app_policy_history
BEGIN SELECT RAISE(ABORT, 'append only'); END;

-- object trigger write_requests_no_update
CREATE TRIGGER write_requests_no_update BEFORE UPDATE ON write_requests
BEGIN SELECT RAISE(ABORT, 'append only'); END;

-- object trigger write_requests_no_delete
CREATE TRIGGER write_requests_no_delete BEFORE DELETE ON write_requests
BEGIN SELECT RAISE(ABORT, 'append only'); END;
