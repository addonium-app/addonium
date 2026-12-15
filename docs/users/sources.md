# Connecting your sources

Addonium gets addons from the sites authors publish them on. You choose which ones it uses, and
in which order. You do this the first time you open Addonium, and you can change it later in
**Settings → Sources**.

<!-- screenshot: the Sources step of setup, with CurseForge selected -->

## The sources

| Source | What you need |
|---|---|
| **CurseForge** | Your own API key (free) |
| **Wago Addons** | Your own API key (for Wago's Patreon supporters) |
| **WoWInterface** | Nothing. Just turn it on. |
| **GitHub** | Coming in a later version |

Turn on at least one source to continue.

## Getting a CurseForge key

1. In Addonium, select **CurseForge** and choose **Open the CurseForge console**.
2. Sign in to the CurseForge for Studios console.
3. Open **API keys** and copy your key.
4. Paste it into Addonium and choose **Verify**.

## Getting a Wago Addons key

Wago gives API keys to its Patreon supporters.

1. In Addonium, select **Wago Addons** and choose **Open Wago API keys**.
2. Sign in to addons.wago.io and create a key.
3. Copy it, paste it into Addonium and choose **Verify**.

## What happens to your key

- **Verify** sends one request to that site, to check that the key works. Nothing else is sent.
- The key is then saved in your Mac's **Keychain**. Addonium never shows it again, never writes it
  to its own files, and never sends it anywhere except to that site.
- **This key is tied to your account; keep it private.** Don't share it or post it in screenshots.
- To remove it, choose **Remove key** in Settings → Sources. You can also delete it in the
  Keychain Access app: look for `app.addonium.addonium`.

## Which source is used

When an addon is on several sources, Addonium prefers the one highest in your list, as long as
that source can deliver it. Some authors don't allow other apps to download their addons from
CurseForge. Addonium respects that and uses another source you've turned on, if the addon is
there. Use the arrows next to each source to change the order.
