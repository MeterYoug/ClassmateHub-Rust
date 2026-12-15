CREATE TABLE seat_student_memo (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  class_id INTEGER NOT NULL,
  student_id INTEGER NOT NULL,
  category TEXT NOT NULL CHECK(category IN ('seating', 'study', 'care', 'other')),
  content TEXT NOT NULL CHECK(length(trim(content)) BETWEEN 1 AND 500),
  created_at TEXT NOT NULL DEFAULT (datetime('now')),
  FOREIGN KEY(student_id, class_id) REFERENCES seat_student(id, class_id)
);
CREATE INDEX seat_student_memo_student ON seat_student_memo(class_id, student_id, id DESC);
