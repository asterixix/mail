-- Conversations the user watches, which the mail list marks and is:watched
-- finds (watched_threads.rs).
CREATE TABLE watched_threads (
  thread_id INTEGER PRIMARY KEY REFERENCES threads(id) ON DELETE CASCADE
);
