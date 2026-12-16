use std::collections::{HashMap, HashSet};

use gpui::Context;
use muxy_app_core::ServerId;
use muxy_client::{Client, ClientEvent};

use super::{AppModel, Quitting};

#[derive(Default)]
pub(super) struct FileConnections {
    clients: HashMap<ServerId, Client>,
    installs: HashMap<ServerId, u64>,
    opening: HashSet<(ServerId, u64)>,
    next_install: u64,
}

impl Drop for FileConnections {
    fn drop(&mut self) {
        for (_, client) in self.clients.drain() {
            client.disconnect();
        }
    }
}

impl AppModel {
    pub(crate) fn reserve_file_job(&mut self) -> u64 {
        self.next_file_job += 1;
        self.next_file_job
    }

    pub(crate) fn file_client(&self, server: ServerId) -> Option<Client> {
        self.file_connections.clients.get(&server).cloned()
    }

    pub(super) fn file_connection_install(&self, server: ServerId) -> Option<u64> {
        self.file_connections.installs.get(&server).copied()
    }

    pub(crate) fn connect_files(&mut self, server: ServerId, cx: &mut Context<Self>) {
        let (sender, receiver) = async_channel::bounded(1);
        let generation = self.generation(server);
        if self
            .file_connections
            .opening
            .contains(&(server, generation))
        {
            return;
        }
        if !self.send(server, crate::boot::Work::FileConnection(sender), cx) {
            return;
        }
        self.file_connections.opening.insert((server, generation));
        cx.spawn(async move |model, cx| {
            let connected = receiver.recv().await;
            let _ = model.update(cx, |model, _| {
                model.file_connections.opening.remove(&(server, generation));
            });
            let Ok(connected) = connected else {
                return;
            };
            let Ok(client) = connected else { return };
            let Some(events) = client.events() else {
                client.disconnect();
                return;
            };
            let (sender, disconnected) = async_channel::bounded(1);
            if std::thread::Builder::new()
                .name("file-connection-events".into())
                .spawn(move || {
                    for event in events {
                        if matches!(event, ClientEvent::Disconnected) {
                            let _ = sender.send_blocking(());
                            break;
                        }
                    }
                })
                .is_err()
            {
                client.disconnect();
                return;
            }
            let installed = model
                .update(cx, |model, cx| {
                    if model.generation(server) != generation || !model.ready(server) {
                        return None;
                    }
                    model.disconnect_files(server);
                    model.file_connections.next_install += 1;
                    let install = model.file_connections.next_install;
                    model
                        .file_connections
                        .clients
                        .insert(server, client.clone());
                    model.file_connections.installs.insert(server, install);
                    model.files_connected(server, cx);
                    Some(install)
                })
                .ok()
                .flatten();
            let Some(install) = installed else {
                client.disconnect();
                return;
            };
            drop(client);
            let _ = disconnected.recv().await;
            let _ = model.update(cx, |model, cx| {
                if model.generation(server) != generation
                    || model.file_connection_install(server) != Some(install)
                {
                    return;
                }
                model.disconnect_files(server);
                if model.ready(server) && model.quitting == super::Quitting::Idle {
                    model.connect_files(server, cx);
                }
            });
        })
        .detach();
    }

    fn files_connected(&mut self, server: ServerId, cx: &mut Context<Self>) {
        self.resume_remote(server, cx);
        self.check_remote_projects(server, cx);
        self.sync_project_icons(cx);
    }

    #[cfg(test)]
    pub(in crate::model) fn set_file_client_for_test(
        &mut self,
        server: ServerId,
        client: Client,
        install: u64,
    ) {
        self.file_connections.clients.insert(server, client);
        self.file_connections.installs.insert(server, install);
    }

    pub(super) fn disconnect_files(&mut self, server: ServerId) {
        self.file_connections.installs.remove(&server);
        if let Some(client) = self.file_connections.clients.remove(&server) {
            client.disconnect();
        }
    }
}
