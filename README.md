# Loupe Enhanced

Loupe Enhanced is a Linux image and video viewer based on GNOME Loupe 50.0.
Open a file and use **←** and **→** to browse photos and videos together in the
order you see in GNOME Files.

- Uses the folder's saved sort criterion and direction when you open it.
- Sorts numbered names naturally, such as `frame1.png`, `frame2.mp4`, and `frame10.png`.
- Includes video playback through GTK. Available formats depend on the installed
  media backend and codecs. MP4 playback was verified on Ubuntu.
- Installs alongside GNOME Loupe as **Image Viewer (Ordered)**.

## Build and install

Use a recent GNOME distribution, such as Ubuntu 26.04, with Rust 1.92 or newer,
Cargo, Meson, Ninja, pkg-config, gettext, itstool, and the GTK 4, libadwaita,
libgweather, Little CMS, and libseccomp development packages. Image loading
requires compatible glycin loaders. Matching the **Starred** sort order
requires the `tinysparql` command and access to the local GNOME Files database.

```sh
git clone https://github.com/VincentAZ/loupe-enhanced.git
cd loupe-enhanced
meson setup _build --prefix="$HOME/.local" --bindir=libexec/loupe-ordered -Dapp_id_suffix=.Ordered
meson compile -C _build
meson install -C _build
```

In GNOME Files, right-click an image or video and choose **Open With** →
**Image Viewer (Ordered)**. Reopen the viewer after changing a folder's sort
order or direction.

To run the Rust tests, use `meson test -C _build cargo-test --print-errorlogs`.

## Technical Details

- Fast GPU-accelerated image rendering with tiled rendering for SVGs
- Extendable and sandboxed image decoding via [glycin](https://gnome.pages.gitlab.gnome.org/glycin/)
- Support for more than 15 image formats by default
- Editing with crop, rotate, and flip for PNG and JPEG
- Extensive support for touchpad and touchscreen gestures
- Accessible presentation of the most important metadata
- Sleek but powerful interface developed in conjunction with GNOME Human Interface Guidelines

![Image Viewer Screenshot](https://static.gnome.org/appdata/gnome-48/loupe/loupe-main.png)

## Supported Image Formats

Image Viewer uses [glycin](https://gitlab.gnome.org/GNOME/glycin) for loading images. You can check [glycin's README](https://gitlab.gnome.org/GNOME/glycin#supported-image-formats) for more details about the formats supported by the default loaders. However, glycin supports adding loaders for additional formats. Therefore, the supported formats on your system may vary and might be changed by installing or removing glycin loaders.

## Upstream and license

Based on [GNOME Loupe](https://gitlab.gnome.org/GNOME/loupe) 50.0 and distributed
under the [GNU General Public License, version 3 or later](COPYING.md).
