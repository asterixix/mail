//! Conversations the user watches, to find them again among other mail.

use std::collections::HashSet;

use crate::{Core, Result, events::CoreEvent};

impl Core {
    pub async fn watched_threads(&self) -> Result<HashSet<i64>> {
        self.db
            .read(|conn| {
                Ok(conn
                    .prepare("SELECT thread_id FROM watched_threads")?
                    .query_map([], |row| row.get(0))?
                    .collect::<rusqlite::Result<_>>()?)
            })
            .await
    }

    /// Watches the conversation from now on, or no longer.
    pub async fn watch_thread(&self, thread_id: i64, watched: bool) -> Result<()> {
        let statement = if watched {
            "INSERT OR IGNORE INTO watched_threads (thread_id) VALUES (?1)"
        } else {
            "DELETE FROM watched_threads WHERE thread_id = ?1"
        };
        self.db
            .write(move |conn| {
                conn.execute(statement, [thread_id])?;
                Ok(())
            })
            .await?;
        self.bus.emit(CoreEvent::MailUpdated {
            thread_ids: vec![thread_id],
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::testutil;

    #[tokio::test]
    async fn a_conversation_is_watched_until_the_user_stops() {
        let folder = tempfile::tempdir().unwrap();
        let core = Core::start(crate::config::Paths::for_tests(folder.path()))
            .await
            .unwrap();
        core.db
            .write(|conn| {
                testutil::seed_account(conn);
                testutil::seed_message(conn, "ana@example.com", "Plans", false);
                testutil::seed_message(conn, "sam@example.com", "Lunch", false);
                Ok(())
            })
            .await
            .unwrap();

        core.watch_thread(1, true).await.unwrap();
        core.watch_thread(1, true).await.unwrap();
        assert_eq!(core.watched_threads().await.unwrap(), HashSet::from([1]));

        core.watch_thread(1, false).await.unwrap();
        assert_eq!(core.watched_threads().await.unwrap(), HashSet::new());
    }
}
