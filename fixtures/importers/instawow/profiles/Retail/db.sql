INSERT INTO pkg VALUES
  ('curse', '900101', 'example-meters', 'Example Meters', 'Synthetic.',
   'https://www.curseforge.com/wow/addons/example-meters', 'https://example.invalid/m.zip',
   '2026-12-01 10:00:00', 'v3.0.0_5550001', 'https://example.invalid/changes'),
  ('github', '900001', 'example/meters-gh', 'meters-gh', 'Synthetic.',
   'https://github.com/example/meters-gh', 'https://example.invalid/g.zip',
   '2026-12-02 10:00:00', 'v1.4.0', 'https://example.invalid/changes'),
  ('wago', 'exAmPl3c', 'example-wago', 'Example Wago Thing', 'Synthetic.',
   'https://addons.wago.io/addons/example-wago', 'https://example.invalid/w.zip',
   '2026-12-03 10:00:00', 'r12', 'https://example.invalid/changes'),
  ('tukui', '-2', 'elvui', 'ElvUI', 'Synthetic.',
   'https://tukui.org/elvui', 'https://example.invalid/e.zip',
   '2026-12-04 10:00:00', '16.04', 'https://example.invalid/changes'),
  ('curse', '900102', 'example-gone', 'Example Gone', 'Synthetic.',
   'https://www.curseforge.com/wow/addons/example-gone', 'https://example.invalid/x.zip',
   '2026-12-05 10:00:00', 'v1_5550002', 'https://example.invalid/changes');
INSERT INTO pkg_folder VALUES
  ('ExampleMeters', 'curse', '900101'),
  ('ExampleMeters_Config', 'curse', '900101'),
  ('ExampleMetersGh', 'github', '900001'),
  ('ExampleWago', 'wago', 'exAmPl3c'),
  ('ElvUI', 'tukui', '-2'),
  ('ElvUI_Options', 'tukui', '-2');
INSERT INTO pkg_options VALUES
  (0, 1, 0, 'curse', '900101'),
  (0, 0, 0, 'github', '900001');
INSERT INTO pkg_version_log (version, install_time, pkg_source, pkg_id) VALUES
  ('v3.0.0_5550001', '2026-12-01 10:05:00', 'curse', '900101');
