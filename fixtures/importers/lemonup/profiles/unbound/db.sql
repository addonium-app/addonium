-- A database no current LemonUp has opened: no bound AddOns folder, so it's skipped.
INSERT INTO addons (name, folder, owned_folders, ownership_source, kind, kind_override, flavor,
    version, git_commit, source, source_url, required_deps, optional_deps, embedded_libs,
    installed_at, updated_at, source_name, release_tag, installed_for) VALUES
    ('Example Unbound', 'ExampleUnbound', '[]', 'none', 'addon', 0, 'retail', '1.0', NULL, 'wago',
     'https://addons.wago.io/addons/example-unbound', '[]', '[]', '[]', 1796000000, 1796000000,
     NULL, NULL, NULL);
