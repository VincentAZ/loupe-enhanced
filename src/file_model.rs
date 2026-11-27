// Copyright (c) 2022-2025 Sophie Herold
// Copyright (c) 2022 Christopher Davis
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU General Public License for more details.
//
// You should have received a copy of the GNU General Public License
// along with this program.  If not, see <http://www.gnu.org/licenses/>.
//
// SPDX-License-Identifier: GPL-3.0-or-later

mod folder_order;

use std::cell::{OnceCell, RefCell};
use std::sync::LazyLock;
use std::time::Instant;

use anyhow::Context;
use gio::prelude::*;
use gio::subclass::prelude::*;
use glib::GString;
use glib::subclass::Signal;
use indexmap::IndexMap;

use folder_order::FolderOrder;

use crate::deps::*;
use crate::util::gettext::*;

const ATTRIBUTES: &str = "standard::name,standard::display-name,standard::type,standard::size,standard::is-hidden,standard::is-backup,standard::fast-content-type,standard::content-type,time::modified,time::access,time::created";

#[derive(Debug, Clone)]
struct Entry {
    file: gio::File,
    name_key: (bool, glib::FilenameCollationKey),
    type_key: (glib::CollationKey, glib::CollationKey),
    video: bool,
    media: bool,
    hidden: bool,
    size: u64,
    modified: u64,
    accessed: u64,
    created: u64,
}

impl Entry {
    fn new(file: gio::File, info: &gio::FileInfo) -> Self {
        let name = info
            .attribute_string(gio::FILE_ATTRIBUTE_STANDARD_DISPLAY_NAME)
            .map(|s| s.to_string())
            .or_else(|| {
                file.basename()
                    .map(|path| path.to_string_lossy().into_owned())
            })
            .unwrap_or_default();
        let content_type = info
            .attribute_string(gio::FILE_ATTRIBUTE_STANDARD_CONTENT_TYPE)
            .or_else(|| info.attribute_string(gio::FILE_ATTRIBUTE_STANDARD_FAST_CONTENT_TYPE))
            .unwrap_or_else(|| gio::content_type_guess(Some(&name), None).0);
        let mime = gio::content_type_get_mime_type(&content_type).unwrap_or_default();
        let video = mime.starts_with("video/");
        let kind = match gio::content_type_get_generic_icon_name(&content_type).as_deref() {
            Some("image-x-generic") => "Image",
            Some("video-x-generic") => "Video",
            Some("text-x-generic") => "Text",
            _ => "Other",
        };
        Self {
            file,
            name_key: (
                name.starts_with(['.', '#']),
                glib::FilenameCollationKey::from(name),
            ),
            type_key: (
                glib::CollationKey::from(gettextrs::dgettext("nautilus", kind)),
                glib::CollationKey::from(mime.as_str()),
            ),
            video,
            media: (video || mime.starts_with("image/"))
                && (!info.has_attribute(gio::FILE_ATTRIBUTE_STANDARD_TYPE)
                    || info.file_type() != gio::FileType::Directory),
            hidden: info.has_attribute(gio::FILE_ATTRIBUTE_STANDARD_IS_HIDDEN) && info.is_hidden()
                || info.has_attribute(gio::FILE_ATTRIBUTE_STANDARD_IS_BACKUP) && info.is_backup(),
            size: info.attribute_uint64(gio::FILE_ATTRIBUTE_STANDARD_SIZE),
            modified: info.attribute_uint64(gio::FILE_ATTRIBUTE_TIME_MODIFIED),
            accessed: info.attribute_uint64(gio::FILE_ATTRIBUTE_TIME_ACCESS),
            created: info.attribute_uint64(gio::FILE_ATTRIBUTE_TIME_CREATED),
        }
    }

    async fn query(file: &gio::File) -> Result<Self, glib::Error> {
        let info = file
            .query_info_future(
                ATTRIBUTES,
                gio::FileQueryInfoFlags::NONE,
                glib::Priority::LOW,
            )
            .await?;
        Ok(Self::new(file.clone(), &info))
    }
}

mod imp {
    use super::*;

    #[derive(Debug, Default)]
    pub struct LpFileModel {
        /// Use and IndexMap such that we can put the elements into an arbitrary
        /// order while still having fast hash access via file URI.
        pub(super) files: RefCell<IndexMap<GString, Entry>>,
        pub(super) directory: OnceCell<gio::File>,
        /// Track file changes.
        pub(super) monitor: OnceCell<gio::FileMonitor>,
        pub(super) order: RefCell<FolderOrder>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for LpFileModel {
        const NAME: &'static str = "LpFileModel";
        type Type = super::LpFileModel;
    }

    impl ObjectImpl for LpFileModel {
        fn signals() -> &'static [Signal] {
            static SIGNALS: LazyLock<Vec<Signal>> = LazyLock::new(|| {
                vec![
                    Signal::builder("changed")
                        .param_types([glib::Type::VARIANT])
                        .build(),
                ]
            });
            SIGNALS.as_ref()
        }
    }
}

glib::wrapper! {
    pub struct LpFileModel(ObjectSubclass<imp::LpFileModel>);
}

impl Default for LpFileModel {
    fn default() -> Self {
        glib::Object::new()
    }
}

impl LpFileModel {
    /// Create with a single element
    pub async fn from_file(file: gio::File) -> Self {
        Self::from_files(vec![file]).await
    }

    pub async fn from_files(files: Vec<gio::File>) -> Self {
        let model = Self::default();
        let common_folder = files.first().and_then(|f| f.parent()).filter(|parent| {
            files.len() > 1 && files.iter().all(|f| f.parent().as_ref() == Some(parent))
        });
        let mut stored_files = IndexMap::new();
        for file in files {
            // Keep explicitly opened files even if their attributes cannot be read,
            // so the page can display the underlying error.
            let entry = Entry::query(&file)
                .await
                .unwrap_or_else(|_| Entry::new(file.clone(), &gio::FileInfo::new()));
            stored_files.insert(file.uri(), entry);
        }
        if let Some(parent) = common_folder {
            model.imp().order.replace(FolderOrder::read(&parent).await);
            model.sort(&mut stored_files);
        }
        *model.imp().files.borrow_mut() = stored_files;

        model
    }

    /// Load all file from the given directory
    ///
    /// This can be used if there are already files present
    pub async fn load_directory(&self, directory: gio::File) -> anyhow::Result<()> {
        let instant = Instant::now();
        self.imp().directory.set(directory.clone()).unwrap();

        self.imp()
            .order
            .replace(FolderOrder::read(&directory).await);

        // Queue changes during enumeration and replay them in notification order.
        // A slower metadata query must not reinsert a file after its deletion.
        let (events, pending) = async_channel::unbounded();
        match directory
            .monitor_directory(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE)
        {
            Ok(monitor) => {
                monitor.connect_changed(move |_, file, target, event| {
                    let _ = events.try_send((event, file.clone(), target.cloned()));
                });
                self.imp().monitor.set(monitor).unwrap();
            }
            Err(err) => tracing::info!("Cannot monitor directory: {err}"),
        }

        let mut new_files = IndexMap::new();

        let enumerator = directory
            .enumerate_children_future(
                ATTRIBUTES,
                gio::FileQueryInfoFlags::NONE,
                glib::Priority::LOW,
            )
            .await
            .context(gettext("Could not list other files in directory."))?;

        loop {
            let batch = enumerator
                .next_files_future(64, glib::Priority::LOW)
                .await?;
            if batch.is_empty() {
                break;
            }
            for info in batch {
                let entry = Entry::new(enumerator.child(&info), &info);
                if self.includes(&entry) {
                    new_files.insert(entry.file.uri(), entry);
                }
            }
        }

        {
            // Here we use a nested scope so that the mutable borrow only lasts as long as
            // we need it

            let mut files = self.imp().files.borrow_mut();
            for (uri, file) in files.iter() {
                new_files.entry(uri.clone()).or_insert_with(|| file.clone());
            }
            *files = new_files;
            self.sort(&mut files);
        }

        let model = self.downgrade();
        glib::spawn_future_local(async move {
            while let Ok((event, file, target)) = pending.recv().await {
                let Some(model) = model.upgrade() else { break };
                model.file_monitor_cb(event, &file, target.as_ref()).await;
            }
        });

        tracing::debug!(
            "Completed loading list of files of '{}' after {:#?}",
            directory.uri(),
            instant.elapsed(),
        );

        Ok(())
    }

    pub fn directory(&self) -> Option<gio::File> {
        self.imp().directory.get().cloned()
    }

    pub fn index_of(&self, file: &gio::File) -> Option<usize> {
        self.imp().files.borrow().get_index_of(&file.uri())
    }

    pub fn n_files(&self) -> usize {
        self.imp().files.borrow().len()
    }

    pub fn contains_file(&self, file: &gio::File) -> bool {
        self.imp().files.borrow().contains_key(&file.uri())
    }

    pub fn before(&self, file: &gio::File) -> Option<gio::File> {
        let index = self.index_of(file)?;

        self.imp()
            .files
            .borrow()
            .get_index(index.checked_sub(1)?)
            .map(|x| &x.1.file)
            .cloned()
    }

    pub fn after(&self, file: &gio::File) -> Option<gio::File> {
        let index = self.index_of(file)?;

        self.imp()
            .files
            .borrow()
            .get_index(index.checked_add(1)?)
            .map(|x| &x.1.file)
            .cloned()
    }

    /// Returns `n` elements before and after given file
    pub fn files_around(&self, file: &gio::File, n: usize) -> IndexMap<GString, gio::File> {
        let Some(index) = self.index_of(file) else {
            tracing::error!("URI not in model: {}", file.uri());
            return IndexMap::new();
        };

        let reduce = n.saturating_sub(index);

        self.imp()
            .files
            .borrow()
            .iter()
            .skip(index.saturating_sub(n))
            .take(2 * n + 1 - reduce)
            .map(|(k, v)| (k.clone(), v.file.clone()))
            .collect()
    }

    /// Return first file
    pub fn first(&self) -> Option<gio::File> {
        self.imp()
            .files
            .borrow()
            .first()
            .map(|x| &x.1.file)
            .cloned()
    }

    /// Returns last file
    pub fn last(&self) -> Option<gio::File> {
        self.imp().files.borrow().last().map(|x| &x.1.file).cloned()
    }

    pub fn remove(&self, file: &gio::File) -> Option<gio::File> {
        self.imp()
            .files
            .borrow_mut()
            .shift_remove(&file.uri())
            .map(|x| x.file)
    }

    fn sort(&self, files: &mut IndexMap<GString, Entry>) {
        let order = self.imp().order.borrow();
        files.sort_by(|_, a, _, b| order.compare(a, b));
    }

    fn includes(&self, entry: &Entry) -> bool {
        entry.media && (!entry.hidden || self.imp().order.borrow().show_hidden)
    }

    pub fn is_video(&self, file: &gio::File) -> bool {
        self.imp()
            .files
            .borrow()
            .get(&file.uri())
            .is_some_and(|e| e.video)
    }

    /// Signal that notifies about added/removed files
    pub fn connect_changed(&self, f: impl Fn(&FileEvent) + 'static) {
        self.connect_local("changed", false, move |args| {
            if let Some(file_event) = args
                .get(1)
                .and_then(|x| x.get().ok())
                .and_then(|x| FileEvent::from_variant(&x))
            {
                f(&file_event);
            } else {
                tracing::error!("Failed to read arguments from 'changed' signal.");
            }

            None
        });
    }

    pub fn emmit_changed(&self, file_event: &FileEvent) {
        self.emit_by_name::<()>("changed", &[&file_event.to_variant()]);
    }

    /// Refresh an entry and notify the view if its position changed.
    async fn update_entry(&self, file: &gio::File) -> Option<FileEvent> {
        let entry = Entry::query(file).await.ok()?;
        if !self.includes(&entry) {
            return self
                .remove(file)
                .map(|_| FileEvent::Removed(file.uri().to_string()));
        }
        let uri = file.uri();
        let mut files = self.imp().files.borrow_mut();
        let before = files.get_index_of(&uri);
        files.insert(uri.clone(), entry);
        self.sort(&mut files);
        (before != files.get_index_of(&uri)).then(|| FileEvent::New(uri.to_string()))
    }

    async fn file_monitor_cb(
        &self,
        event: gio::FileMonitorEvent,
        file: &gio::File,
        target: Option<&gio::File>,
    ) {
        use gio::FileMonitorEvent::*;
        let change = match event {
            Created | MovedIn | ChangesDoneHint | AttributeChanged => self.update_entry(file).await,
            Deleted | MovedOut | Unmounted => self
                .remove(file)
                .map(|_| FileEvent::Removed(file.uri().to_string())),
            Renamed => {
                let Some(target) = target else { return };
                let removed = self.remove(file).is_some();
                let added = self.update_entry(target).await;
                if removed && self.contains_file(target) {
                    Some(FileEvent::Moved(
                        file.uri().to_string(),
                        target.uri().to_string(),
                    ))
                } else if removed {
                    Some(FileEvent::Removed(file.uri().to_string()))
                } else {
                    added
                }
            }
            _ => None,
        };
        if let Some(change) = change {
            self.emmit_changed(&change);
        }
    }
}

#[derive(Debug, glib::Variant)]
pub enum FileEvent {
    New(String),
    Removed(String),
    Moved(String, String),
}
