-- Increment only. The v1 catalog remains byte-for-byte unchanged.
-- object table display_settings
CREATE TABLE display_settings (
    singleton INTEGER PRIMARY KEY CHECK (singleton=1),
    locale INTEGER NOT NULL CHECK (locale BETWEEN 0 AND 4),
    guide INTEGER NOT NULL CHECK (guide BETWEEN 0 AND 4),
    boundary INTEGER NOT NULL CHECK (boundary>=0),
    blur INTEGER NOT NULL CHECK (blur BETWEEN 0 AND 40),
    opacity INTEGER NOT NULL CHECK (opacity BETWEEN 0 AND 100),
    CHECK ((guide=0)=(boundary=0))
) STRICT;

-- object table wallpaper
CREATE TABLE wallpaper (
    singleton INTEGER PRIMARY KEY CHECK (singleton=1),
    image BLOB CHECK (length(image) BETWEEN 1 AND 16777216)
) STRICT;

-- object table review_batches
CREATE TABLE review_batches (
    batch_no INTEGER PRIMARY KEY CHECK (batch_no>0),
    root_id BLOB NOT NULL UNIQUE CHECK (length(root_id)=16),
    digest BLOB NOT NULL CHECK (length(digest)=32),
    action INTEGER NOT NULL CHECK (action IN (1,2,3)),
    reverses INTEGER UNIQUE REFERENCES review_batches(batch_no) ON DELETE RESTRICT,
    result_version INTEGER NOT NULL UNIQUE CHECK (result_version>0),
    members INTEGER NOT NULL CHECK (members BETWEEN 1 AND 10000),
    modified INTEGER NOT NULL CHECK (modified BETWEEN -62135596800000000 AND 253402300799999999),
    CHECK ((action=3)=(reverses IS NOT NULL) AND (reverses IS NULL OR reverses<batch_no))
) STRICT;

-- object table review_members
CREATE TABLE review_members (
    batch_no INTEGER NOT NULL REFERENCES review_batches(batch_no) ON DELETE RESTRICT,
    session_id BLOB NOT NULL,
    revision_no INTEGER NOT NULL,
    basis INTEGER NOT NULL CHECK (basis BETWEEN 0 AND 2),
    PRIMARY KEY(batch_no,session_id),
    UNIQUE(session_id,revision_no),
    FOREIGN KEY(session_id,revision_no) REFERENCES revisions(session_id,revision_no) ON DELETE RESTRICT
) STRICT, WITHOUT ROWID;

-- object table calendar_segments
CREATE TABLE calendar_segments (
    value_id INTEGER NOT NULL REFERENCES session_values(value_id) ON DELETE RESTRICT,
    starts INTEGER NOT NULL,
    ends INTEGER NOT NULL CHECK (ends>starts),
    minutes INTEGER NOT NULL CHECK (abs(minutes)<1440),
    PRIMARY KEY(value_id,starts)
) STRICT, WITHOUT ROWID;

-- object trigger reserve_root
CREATE TRIGGER reserve_root BEFORE INSERT ON review_batches
WHEN EXISTS(SELECT 1 FROM write_requests WHERE request_id=NEW.root_id)
BEGIN
    SELECT RAISE(ABORT, 'request conflict');
END;

-- object trigger reserve_member
CREATE TRIGGER reserve_member BEFORE INSERT ON write_requests
WHEN EXISTS(SELECT 1 FROM review_batches WHERE root_id=NEW.request_id)
BEGIN
    SELECT RAISE(ABORT, 'request conflict');
END;

-- object trigger review_batches_no_update
CREATE TRIGGER review_batches_no_update BEFORE UPDATE ON review_batches
BEGIN
    SELECT RAISE(ABORT, 'immutable');
END;

-- object trigger review_batches_no_delete
CREATE TRIGGER review_batches_no_delete BEFORE DELETE ON review_batches
BEGIN
    SELECT RAISE(ABORT, 'immutable');
END;

-- object trigger review_members_no_update
CREATE TRIGGER review_members_no_update BEFORE UPDATE ON review_members
BEGIN
    SELECT RAISE(ABORT, 'immutable');
END;

-- object trigger review_members_no_delete
CREATE TRIGGER review_members_no_delete BEFORE DELETE ON review_members
BEGIN
    SELECT RAISE(ABORT, 'immutable');
END;

-- object trigger calendar_segments_no_update
CREATE TRIGGER calendar_segments_no_update BEFORE UPDATE ON calendar_segments
BEGIN
    SELECT RAISE(ABORT, 'immutable');
END;

-- object trigger calendar_segments_no_delete
CREATE TRIGGER calendar_segments_no_delete BEFORE DELETE ON calendar_segments
BEGIN
    SELECT RAISE(ABORT, 'immutable');
END;
