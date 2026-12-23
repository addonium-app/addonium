# Privacy: what Addonium sends

Addonium has no account, no server of its own and no analytics. It goes online only when you do
something that needs it, or when you turned on a setting that does.

## When Addonium goes online

| When | Where | What is sent |
|---|---|---|
| You **Verify** a key, or import keys from instawow | That source's site | One request with each key, to check it works |
| A **check** for your addons (when you ask, or when Addonium starts if you turned that on) | The sources you turned on | What's needed to find your addons: project IDs from their files, fingerprints of their files (numbers worked out from the files, not the files themselves), and for addons it can't place otherwise, the addon's name as a search. Your key for that site |
| You **search** under **Find more** | The sources you turned on, except GitHub and GitLab | What you typed and the game version. Your key for that site |
| Search results with a **logo** | The address the source gave for it | An ordinary image download, without your key. Logos are kept only until you quit Addonium |
| You **install** an addon you found | Its source, then its download server | Which release to get, as for an update |
| You **update** or **roll back** an addon | The addon's source, then its download server | Which release to get. Downloads never carry your key |
| A check for **Addonium updates** (when you ask, or once a day if you turned that on) | addonium.app | Nothing: Addonium reads one small file |
| You click a **link**, such as an addon's page | Your web browser opens it | Whatever that site asks your browser for |

The sources are CurseForge (`api.curseforge.com`), Wago Addons (`addons.wago.io`), WoWInterface
(`api.mmoui.com`), GitHub (`api.github.com`), GitLab (`gitlab.com`) and Tukui (`api.tukui.org`).
Addonium only contacts
the ones you turned on.

Every request says it comes from Addonium and its version, with a link to addonium.app. It never
includes your name, your email or anything about your computer. Like any website, each site sees
your IP address, and its own privacy policy applies.

## What stays on your computer

- **Your keys** are kept in your system's keychain and only ever sent to the site they belong to.
  See [What happens to your key](sources.md#what-happens-to-your-key).
- **Your addons, where they come from, and your settings** are kept in Addonium's data folder.
- **Backups** of your addon settings go to the backup folder you chose.
- **Switching from another manager** reads that manager's files on this computer. Nothing is
  sent anywhere.
- **The sync folder**, if you choose one, will get a file describing your setup once sync
  arrives; nothing is written there yet. Your sync service (Dropbox, iCloud Drive and the like)
  uploads it, not Addonium, and it never contains your keys.

The website's [privacy policy](https://addonium.app/privacy/) covers addonium.app itself.
