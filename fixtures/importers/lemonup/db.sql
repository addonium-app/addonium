-- The default profile, bound to the retail AddOns folder.
INSERT INTO lemonup_meta (key, value) VALUES
    ('bound_addon_dir', '{WOW}/_retail_/Interface/AddOns'),
    ('last_known_game', 'retail	{WOW}/_retail_/Interface/AddOns');
INSERT INTO addons (name, folder, owned_folders, ownership_source, kind, kind_override, flavor,
    version, git_commit, source, source_url, required_deps, optional_deps, embedded_libs,
    installed_at, updated_at, source_name, release_tag, installed_for) VALUES
    -- Wago, by slug, with a folder it owns.
    ('ExampleRaidFrames TOC Title', 'ExampleRaidFrames', '[{"name":"ExampleRaidFrames_Options"}]',
     'managed', 'addon', 0, 'retail', '3.2.1', NULL, 'wago',
     'https://addons.wago.io/addons/example-raid-frames', '[]', '[]', '[]', 1796000000, 1796000000,
     'Example Raid Frames', NULL, 'retail'),
    ('Example Pins', 'ExamplePins', '[]', 'none', 'addon', 0, 'retail', '1.4', NULL,
     'wowinterface', 'https://www.wowinterface.com/downloads/info90002.html', '[]', '[]', '[]',
     1796000000, 1796000000, 'Example Pins', NULL, 'retail'),
    -- A GitHub release install: the tag is the installed version.
    ('Example Bars', 'ExampleBars', '[]', 'none', 'addon', 0, 'retail', '2.0.0', NULL, 'github',
     'https://github.com/Example/Example-Bars', '[]', '[]', '[]', 1796000000, 1796000000, NULL,
     'v2.0.0', 'retail'),
    -- From the source code: a commit, and the TOC's version (the tag is left over).
    ('Example Git', 'ExampleGit', '[]', 'none', 'addon', 0, 'retail', '1.1', 'abc1234def', 'github',
     'https://github.com/example/example-git', '[]', '[]', '[]', 1796000000, 1796000000, NULL,
     'v1.0', 'retail'),
    ('ElvUI', 'ElvUI', '[{"name":"ElvUI_Options"},{"name":"ElvUI_Libraries"}]', 'managed', 'addon',
     0, 'retail', '13.80', NULL, 'tukui', 'https://tukui.org/elvui', '[]', '[]', '[]', 1796000000,
     1796000000, 'ElvUI', NULL, 'retail'),
    -- Skipped: a manual install, and a source this version doesn't know.
    ('Example Manual', 'ExampleManual', '[]', 'none', 'addon', 0, 'retail', '1.0', NULL, 'manual',
     NULL, '[]', '[]', '[]', 1796000000, 1796000000, NULL, NULL, NULL),
    ('Example Future', 'ExampleFuture', '[]', 'none', 'addon', 0, 'retail', '1.0', NULL,
     'curseforge', 'https://www.curseforge.com/wow/addons/example-future', '[]', '[]', '[]',
     1796000000, 1796000000, NULL, NULL, NULL),
    -- owned_folders that aren't JSON: the main folder alone.
    ('Example Bad Owned', 'ExampleBadOwned', 'not json', 'scan_inferred', 'addon', 0, 'retail',
     '1.0', NULL, 'wago', 'https://addons.wago.io/addons/example-bad-owned', '[]', '[]', '[]',
     1796000000, 1796000000, NULL, NULL, 'retail'),
    -- Owned folders that aren't plain folder names are dropped.
    ('Example Owned', 'ExampleOwned',
     '[{"name":".."},{"name":"ExampleOwnedBell\u0007"},{"name":".hidden"},{"name":"ExampleOwned_Data"},{"name":"exampleowned"}]',
     'managed', 'addon', 0, 'retail', '5.0', NULL, 'wowinterface',
     'https://www.wowinterface.com/downloads/info90003-ExampleOwned.html', '[]', '[]', '[]',
     1796000000, 1796000000, 'Example Owned', NULL, 'retail'),
    -- Skipped: a main folder that isn't a folder name, a hostile Wago slug, a URL that isn't text.
    ('Example Dots', '..', '[]', 'none', 'addon', 0, 'retail', '1.0', NULL, 'github',
     'https://github.com/example/dots', '[]', '[]', '[]', 1796000000, 1796000000, NULL, NULL, NULL),
    ('Example Hostile', 'ExampleHostile', '[]', 'none', 'addon', 0, 'retail', '1.0', NULL, 'wago',
     'https://addons.wago.io/addons/..%2F..', '[]', '[]', '[]', 1796000000, 1796000000, NULL, NULL,
     NULL),
    ('Example Number', 'ExampleNumber', '[]', 'none', 'addon', 0, 'retail', '1.0', NULL, 'wago', 42,
     '[]', '[]', '[]', 1796000000, 1796000000, NULL, NULL, NULL);
