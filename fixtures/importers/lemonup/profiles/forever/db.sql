INSERT INTO lemonup_meta (key, value) VALUES
    ('bound_addon_dir', '{WOW}/_forever_/Interface/AddOns');
-- Wago's page by ID (LemonUp's fallback when Wago gives no page), no source name.
INSERT INTO addons (name, folder, owned_folders, ownership_source, kind, kind_override, flavor,
    version, git_commit, source, source_url, required_deps, optional_deps, embedded_libs,
    installed_at, updated_at, source_name, release_tag, installed_for) VALUES
    ('Example Raid Frames', 'ExampleRaidFrames', '[]', 'none', 'addon', 0, 'forever', '3.1.0', NULL,
     'wago', 'https://addons.wago.io/addons/exRaid01', '[]', '[]', '[]', 1796000000, 1796000000,
     NULL, NULL, 'forever');
