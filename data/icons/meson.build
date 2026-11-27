scalable_dir = 'hicolor' / 'scalable' / 'apps'

install_data(
  scalable_dir / '@0@.svg'.format(app_id == 'org.gnome.Loupe.Ordered' ? 'org.gnome.Loupe' : app_id),
  install_dir: datadir / 'icons' / scalable_dir,
  rename: '@0@.svg'.format(app_id),
)

symbolic_dir = 'hicolor' / 'symbolic' / 'apps'

install_data(
  symbolic_dir / 'org.gnome.Loupe-symbolic.svg',
  install_dir: datadir / 'icons' / symbolic_dir,
  rename: '@0@-symbolic.svg'.format(app_id),
)
