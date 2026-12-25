//! Conversations the user watches, on the rows of the mail list and in the
//! menus that change it (ui/watched-mail.slint).

use super::*;
use crate::reader_host::row;
use flectar_mail_core::{Core, error::CoreError};
use std::collections::HashSet;

struct Env {
    state: Rc<RefCell<InboxState>>,
    runtime: tokio::runtime::Handle,
}

thread_local! {
    static ENV: RefCell<Option<Rc<Env>>> = const { RefCell::new(None) };
    static WATCHED: RefCell<HashSet<i64>> = RefCell::default();
}

pub(super) fn install(
    app: &AppWindow,
    state: &Rc<RefCell<InboxState>>,
    runtime: &tokio::runtime::Handle,
) {
    let env = Rc::new(Env {
        state: Rc::clone(state),
        runtime: runtime.clone(),
    });
    ENV.set(Some(Rc::clone(&env)));
    let host = ReaderRef::main(app).host();
    app.global::<WatchMail>()
        .on_watch_row(move |row_id, watched| {
            let thread_id = {
                let state = env.state.borrow();
                let row = state.messages.iter().find(|message| message.id == row_id);
                row.and_then(|row| row.thread_id)
            };
            if let Some(thread_id) = thread_id {
                env.watch(&host, thread_id, watched);
            }
        });
    attach(&ReaderRef::main(app));
}

pub(super) fn core_ready(app: &AppWindow, core: Arc<Core>) {
    let Some(env) = ENV.with_borrow(Clone::clone) else {
        return;
    };
    let this = Rc::clone(&env);
    env.spawn(
        &ReaderRef::main(app).host(),
        async move { core.watched_threads().await },
        move |reader, watched| match watched {
            Ok(watched) => {
                WATCHED.set(watched);
                this.show_again(&reader);
            }
            Err(error) => tracing::warn!(%error, "the watched conversations could not be read"),
        },
    );
}

/// The choice in the menu of a reader, for the conversation it shows.
pub(super) fn attach(reader: &ReaderRef) {
    let Some(env) = ENV.with_borrow(Clone::clone) else {
        return;
    };
    let host = reader.host();
    reader
        .global::<WatchMail>()
        .on_watch_conversation(move |watched| {
            if let Some(row) = row(&env.state, host.key())
                && let Some(thread_id) = row.thread_id
            {
                env.watch(&host, thread_id, watched);
            }
        });
}

pub(super) fn is_watched(row: &MailMessage) -> bool {
    row.thread_id
        .is_some_and(|thread_id| WATCHED.with_borrow(|watched| watched.contains(&thread_id)))
}

/// Has the reader's menu say whether the conversation it shows is watched.
pub(super) fn show_selected(reader: &ReaderRef, state: &RefCell<InboxState>) {
    reader
        .global::<WatchMail>()
        .set_conversation_watched(row(state, reader.key()).is_some_and(|row| is_watched(&row)));
}

impl Env {
    fn watch(self: &Rc<Self>, host: &ReaderHost, thread_id: i64, watched: bool) {
        let core = self
            .state
            .borrow()
            .core
            .as_ref()
            .map(CoreMailSource::account_preferences_core);
        let Some(core) = core else {
            return;
        };
        let this = Rc::clone(self);
        self.spawn(
            host,
            async move { core.watch_thread(thread_id, watched).await },
            move |reader, saved| {
                if let Err(error) = saved {
                    let failed = UiMessage::detail("Could not save the choice: {}", error);
                    return crate::undo::tell(reader.app(), failed);
                }
                WATCHED.with_borrow_mut(|threads| {
                    if watched {
                        threads.insert(thread_id);
                    } else {
                        threads.remove(&thread_id);
                    }
                });
                this.show_again(&reader);
            },
        );
    }

    fn show_again(&self, reader: &ReaderRef) {
        crate::mail_view_model::refresh_rows_only(reader.app(), &self.state, &self.runtime);
        crate::reader_host::for_each_reader(reader.app(), |reader| {
            show_selected(reader, &self.state);
        });
    }

    /// Run `work` on the runtime and `apply` its result to a reader on the
    /// UI thread, while its window is open.
    fn spawn<T: Send + 'static>(
        &self,
        host: &ReaderHost,
        work: impl Future<Output = Result<T, CoreError>> + Send + 'static,
        apply: impl FnOnce(ReaderRef, Result<T, String>) + 'static,
    ) {
        let host = host.clone();
        let task = self.runtime.spawn(work);
        let abort = task.abort_handle();
        if slint::spawn_local(async move {
            let result = match task.await {
                Ok(result) => result.map_err(|error| error.to_string()),
                Err(error) => Err(error.to_string()),
            };
            if let Some(reader) = host.upgrade() {
                apply(reader, result);
            }
        })
        .is_err()
        {
            abort.abort();
        }
    }
}
