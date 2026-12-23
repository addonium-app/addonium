# Connecting your sources

Addon authors publish their addons on websites. Addonium calls these **sources**, and gets your
addons straight from them. You choose which ones it uses, and in which order. You do this the
first time you open Addonium, right after the welcome screen. You can change it later in
**Settings → Sources**.

<!-- screenshot: the Sources step of setup, with CurseForge selected -->

## The sources

| Source | What you need |
|---|---|
| **CurseForge** | Your own API key (free) |
| **Wago Addons** | Your own API key (for Wago's Patreon supporters) |
| **WoWInterface** | Nothing. Just turn it on. |
| **GitHub** | Nothing. A free token is optional. |
| **GitLab** | Nothing. A free token is optional. |
| **Tukui** (ElvUI and Tukui) | Nothing. Just turn it on. |

Turn on at least one source to continue.

## Getting a CurseForge key

CurseForge gives you a free personal key.

1. Log in or sign up to the [CurseForge for Studios console](https://console.curseforge.com/).
2. Click **API keys** in the sidebar, or
   [open API keys directly](https://console.curseforge.com/?#/api-keys).
3. Click the copy icon next to your key.
4. Paste it into Addonium and choose **Verify**.

<!-- screenshot: the CurseForge console's API keys page, with the copy icon highlighted -->

## Getting a Wago Addons key

Wago gives API keys to people who support it on Patreon, at the **Addon Supporter** tier or
higher. The cheaper **Supporter** tier doesn't include a key. The key is shown on one page only.

1. Open the [Wago Patreon page](https://addons.wago.io/patreon).
2. Sign in with your **Patreon** account. If Wago asks you to create a Wago account first, do
   that, then open the page again.
3. Copy the API key shown on the page.
4. Paste it into Addonium and choose **Verify**.

## Adding a GitHub token (optional)

GitHub works without a key, but without one it allows only 60 checks an hour. That's enough for a
handful of addons from GitHub. A free token raises the limit to 5,000.

1. Open [new fine-grained token](https://github.com/settings/personal-access-tokens/new) on
   GitHub and sign in.
2. Give it a name. Under **Repository access**, leave **Public repositories**. It needs no
   permissions.
3. Choose **Generate token** and copy it.
4. In Addonium, choose **Add a GitHub token (optional)**, paste it and choose **Verify**.

GitHub addons are found through your old addon manager's records and through links on other
sources. Addonium only installs files the author uploaded to a release.

## Adding a GitLab token (optional)

GitLab works without a key, but without one it allows only 60 checks an hour. A free token
raises that limit.

1. In Addonium, choose **GitLab**, then **new personal access token**. GitLab opens in your
   browser, with the name and the **read_api** scope already filled in. Sign in if asked.
2. Choose an expiry date. GitLab tokens always expire: when yours does, add a new one.
3. Create the token and copy it.
4. In Addonium, choose **Add a GitLab token (optional)**, paste it and choose **Verify**.

Addonium uses gitlab.com only. It installs files the author added to a release, and only when
they're on gitlab.com itself: a release file hosted on another website isn't downloaded.

## Bringing your keys from instawow

If you use instawow, Addonium can take your CurseForge, Wago Addons and GitHub keys from it.

1. Below the list of sources, choose **Import keys from instawow…**.
2. Read what happens, then choose **Import keys**.

Addonium reads instawow's settings file once, and nothing else in it matters to Addonium. It
checks each key with its site and stores the ones that work in your keychain. If you already
added a key for a source here, Addonium keeps yours. You see what happened for each source, but
never the keys. Nothing in instawow changes.

## What happens to your key

- **Verify** sends one request to that site, to check that the key works. Nothing else is sent.
- The key is then stored securely on this computer, in your system's keychain (on a Mac, the
  **Keychain**). Addonium never shows it again, never writes it to its own files, and never sends
  it anywhere except to that site.
- **This key is tied to your account; keep it private.** Don't share it or post it in screenshots.
- To remove it, choose **Remove key** in Settings → Sources. On a Mac you can also delete it in
  the Keychain Access app: look for `app.addonium.addonium`.

## Which source is used

When an addon is on several sources, Addonium prefers the one highest in your list, as long as
that source can deliver it. Some authors don't allow other apps to download their addons from
CurseForge. Addonium respects that and uses another source you've turned on, if the addon is
there. Use the arrows next to each source to change the order.

## Keeping previous versions for rollback

Wago Addons, WoWInterface and Tukui only offer each addon's newest release, so Addonium can't
download an earlier version from them to roll back. Select one of them and turn on **Keep the
previous version for rollback** to have Addonium keep a copy of the version each update
replaces. Then **Roll back** works for addons from that source (see
[Updating your addons](updating.md)).

- It's off unless you turn it on.
- The copies use extra disk space, about as much again as those addons. The setting shows how much
  they use now.
- Turning it off deletes the copies. Your addons stay as they are.
- CurseForge, GitHub and GitLab don't need it: they keep older releases, so Addonium downloads
  them again.
