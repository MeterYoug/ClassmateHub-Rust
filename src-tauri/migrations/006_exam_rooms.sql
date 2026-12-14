CREATE TABLE exam_arrangement (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  name TEXT NOT NULL CHECK(length(trim(name)) > 0),
  note TEXT NOT NULL DEFAULT '',
  confirmed INTEGER NOT NULL DEFAULT 0 CHECK(confirmed IN (0, 1)),
  revision INTEGER NOT NULL DEFAULT 1 CHECK(revision > 0),
  strategy TEXT NOT NULL CHECK(strategy IN ('spread_class', 'random')),
  fill_mode TEXT NOT NULL CHECK(fill_mode IN ('sequential', 'proportional')),
  numbering_mode TEXT NOT NULL CHECK(numbering_mode IN ('snake_column', 'row_major')),
  exam_no_prefix TEXT NOT NULL DEFAULT '',
  next_exam_no INTEGER NOT NULL DEFAULT 1 CHECK(next_exam_no > 0),
  seed TEXT NOT NULL DEFAULT '0',
  source_class_ids TEXT NOT NULL DEFAULT '[]',
  created_at TEXT NOT NULL DEFAULT (datetime('now')),
  updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE TABLE exam_arrangement_candidate (
  id INTEGER PRIMARY KEY,
  arrangement_id INTEGER NOT NULL REFERENCES exam_arrangement(id) ON DELETE CASCADE,
  student_id INTEGER NOT NULL,
  class_id INTEGER NOT NULL,
  class_name TEXT NOT NULL CHECK(length(trim(class_name)) > 0),
  student_no TEXT NOT NULL CHECK(length(trim(student_no)) > 0),
  student_name TEXT NOT NULL CHECK(length(trim(student_name)) > 0),
  excluded INTEGER NOT NULL DEFAULT 0 CHECK(excluded IN (0, 1)),
  exam_no TEXT NOT NULL DEFAULT '',
  UNIQUE(arrangement_id, id),
  UNIQUE(arrangement_id, student_id)
);
CREATE UNIQUE INDEX exam_candidate_exam_no
  ON exam_arrangement_candidate(arrangement_id, exam_no) WHERE length(exam_no) > 0;
CREATE TABLE exam_arrangement_room (
  id INTEGER PRIMARY KEY,
  arrangement_id INTEGER NOT NULL REFERENCES exam_arrangement(id) ON DELETE CASCADE,
  room_order INTEGER NOT NULL CHECK(room_order > 0),
  room_code TEXT NOT NULL CHECK(length(trim(room_code)) > 0),
  room_name TEXT NOT NULL CHECK(length(trim(room_name)) > 0),
  source_class_id INTEGER,
  source_classroom_id INTEGER,
  source_classroom_name TEXT NOT NULL DEFAULT '',
  rows INTEGER NOT NULL CHECK(rows BETWEEN 1 AND 50),
  columns INTEGER NOT NULL CHECK(columns BETWEEN 1 AND 50),
  podium TEXT NOT NULL CHECK(podium IN ('front', 'back', 'left', 'right')),
  layout_json TEXT NOT NULL,
  UNIQUE(arrangement_id, id),
  UNIQUE(arrangement_id, room_order),
  UNIQUE(arrangement_id, room_code)
);
CREATE TABLE exam_arrangement_seat (
  arrangement_id INTEGER NOT NULL,
  room_id INTEGER NOT NULL,
  candidate_id INTEGER NOT NULL,
  row_number INTEGER NOT NULL CHECK(row_number > 0),
  column_number INTEGER NOT NULL CHECK(column_number > 0),
  locked INTEGER NOT NULL DEFAULT 0 CHECK(locked IN (0, 1)),
  PRIMARY KEY(arrangement_id, candidate_id),
  UNIQUE(room_id, row_number, column_number),
  FOREIGN KEY(arrangement_id, room_id) REFERENCES exam_arrangement_room(arrangement_id, id) ON DELETE CASCADE,
  FOREIGN KEY(arrangement_id, candidate_id) REFERENCES exam_arrangement_candidate(arrangement_id, id) ON DELETE CASCADE
);
CREATE INDEX exam_seat_arrangement_room ON exam_arrangement_seat(arrangement_id, room_id);
