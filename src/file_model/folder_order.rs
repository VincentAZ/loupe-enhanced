// SPDX-License-Identifier: GPL-3.0-or-later

use std::{cmp::Ordering, collections::HashSet};

use gio::prelude::*;

use super::Entry;
use crate::deps::*;

const SORT_BY: &str = "metadata::nautilus-icon-view-sort-by";
const REVERSED: &str = "metadata::nautilus-icon-view-sort-reversed";

#[derive(Debug, Default, PartialEq)]
enum SortBy {
    #[default]
    Name,
    Size,
    Modified,
    Accessed,
    Created,
    Type,
    Starred,
}

impl SortBy {
    fn parse(attribute: &str) -> Self {
        match attribute {
            "size" => Self::Size,
            "mtime" | "date_modified" => Self::Modified,
            "atime" | "date_accessed" => Self::Accessed,
            "btime" | "date_created" => Self::Created,
            "type" => Self::Type,
            "starred" => Self::Starred,
            _ => Self::Name,
        }
    }
}

#[derive(Debug, Default)]
pub(super) struct FolderOrder {
    sort_by: SortBy,
    reversed: bool,
    pub(super) show_hidden: bool,
    stars: HashSet<String>,
}

impl FolderOrder {
    pub(super) async fn read(folder: &gio::File) -> Self {
        let mut order = Self::default();
        let settings = |id| {
            gio::SettingsSchemaSource::default()?
                .lookup(id, true)
                .map(|schema| gio::Settings::new_full(&schema, gio::SettingsBackend::NONE, None))
        };
        if let Some(settings) = settings("org.gnome.nautilus.preferences") {
            order.sort_by = SortBy::parse(&settings.string("default-sort-order"));
            order.reversed = settings.boolean("default-sort-in-reverse-order");
        }
        if let Some(settings) = settings("org.gtk.gtk4.Settings.FileChooser") {
            order.show_hidden = settings.boolean("show-hidden");
        }
        if glib::user_special_dir(glib::UserDirectory::Downloads)
            .is_some_and(|path| folder.equal(&gio::File::for_path(path)))
        {
            order.sort_by = SortBy::Modified;
            order.reversed = true;
        }
        if let Ok(info) = folder
            .query_info_future(
                &format!("{SORT_BY},{REVERSED}"),
                gio::FileQueryInfoFlags::NONE,
                glib::Priority::DEFAULT,
            )
            .await
        {
            if let Some(value) = info.attribute_string(SORT_BY) {
                order.sort_by = SortBy::parse(&value);
            }
            if let Some(value) = info.attribute_string(REVERSED) {
                order.reversed = value.eq_ignore_ascii_case("true");
            }
        }
        if order.sort_by == SortBy::Starred {
            order.stars = starred_uris().await.unwrap_or_default();
        }
        order
    }

    pub(super) fn compare(&self, a: &Entry, b: &Entry) -> Ordering {
        let key = match self.sort_by {
            SortBy::Name => Ordering::Equal,
            SortBy::Modified => a.modified.cmp(&b.modified),
            SortBy::Accessed => a.accessed.cmp(&b.accessed),
            SortBy::Created => a.created.cmp(&b.created),
            SortBy::Size => a.size.cmp(&b.size),
            SortBy::Type => a.type_key.cmp(&b.type_key),
            SortBy::Starred => self
                .stars
                .contains(b.file.uri().as_str())
                .cmp(&self.stars.contains(a.file.uri().as_str())),
        };
        let order = key
            .then_with(|| a.name_key.cmp(&b.name_key))
            .then_with(|| a.file.basename().cmp(&b.file.basename()));
        if self.reversed {
            order.reverse()
        } else {
            order
        }
    }
}

// Nautilus stores stars in its local TinySPARQL database. Read it once, only
// for folders using this criterion. Older desktops may lack the query utility.
async fn starred_uris() -> Option<HashSet<String>> {
    let store = glib::user_data_dir().join("nautilus/tags");
    if !store.is_dir() {
        return None;
    }
    let proc = gio::Subprocess::newv(
        &[
            "tinysparql".as_ref(),
            "query".as_ref(),
            "-d".as_ref(),
            store.as_os_str(),
            "-q".as_ref(),
            "SELECT ?file { ?file a nautilus:File ; nautilus:starred true }".as_ref(),
        ],
        gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_SILENCE,
    )
    .ok()?;
    let (stdout, _) = proc.communicate_utf8_future(None).await.ok()?;
    Some(
        stdout?
            .lines()
            .map(str::trim)
            .filter(|line| line.contains("://"))
            .map(str::to_owned)
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn media(name: &str, mime: &str, modified: u64) -> Entry {
        let info = gio::FileInfo::new();
        info.set_display_name(name);
        info.set_file_type(gio::FileType::Regular);
        info.set_content_type(mime);
        info.set_attribute_uint64(gio::FILE_ATTRIBUTE_TIME_MODIFIED, modified);
        Entry::new(gio::File::for_path(name), &info)
    }

    #[test]
    fn numbered_images_and_video_share_one_sequence() {
        let files = [
            media("frame10.png", "image/png", 1),
            media("frame2.mp4", "video/mp4", 3),
            media("frame1.png", "image/png", 2),
        ];
        assert!(files[1].media && files[1].video);
        assert!(!media("notes.txt", "text/plain", 4).media);
        for (sort_by, reversed, expected) in [
            (SortBy::Name, false, [2, 1, 0]),
            (SortBy::Modified, true, [1, 2, 0]),
        ] {
            let order = FolderOrder {
                sort_by,
                reversed,
                ..Default::default()
            };
            let mut indexes = [0, 1, 2];
            indexes.sort_by(|&a, &b| order.compare(&files[a], &files[b]));
            assert_eq!(indexes, expected);
        }
    }

    #[test]
    fn reversing_date_order_also_reverses_name_ties() {
        let a = media("frame2.png", "image/png", 5);
        let b = media("frame10.png", "image/png", 5);
        let order = FolderOrder {
            sort_by: SortBy::Modified,
            reversed: true,
            ..Default::default()
        };
        assert_eq!(order.compare(&a, &b), Ordering::Greater);
    }
}
