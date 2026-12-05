# Publishing the FlowShip Chrome extension

The extension lives in `extensions/chrome`. It lets Flow work in Chrome tabs, in a background tab in Ghost mode. This page is the owner's checklist for putting it on the Chrome Web Store, and for trying it on this Mac before that. The facts come from Chrome's own documentation (developer.chrome.com, read on 2026-12-04); the last section lists what could not be confirmed.

## What you are uploading

| Thing | Value |
|---|---|
| Name | FlowShip for Chrome |
| What it is | A Manifest V3 extension with no build step and no remote code. It is an MCP server; the FlowShip app is its client. |
| How it reaches FlowShip | Chrome native messaging. FlowShip.app contains the program Chrome starts (`flowship-mcp`); it relays to FlowShip on this Mac. No port is open, and the extension makes no network requests. |
| Permissions it asks at install | `nativeMessaging`, `scripting`, `alarms` |
| Permission it asks later, when the user clicks Allow on all sites | access to all websites (`<all_urls>`, optional) |
| Version | The same as the app, in `apps/desktop/package.json` and `extensions/chrome/manifest.json`. Each upload must have a higher number than the one before. |
| The zip | `dist/extension/flowship-chrome-<version>.zip`, made by `node scripts/build-extension.mjs` |
| Development id | `gibhhbigkpclpjpanjagojaapjdibdkm` (from the `key` in the manifest; the zip leaves the key out). The key is public in this repository, so anyone can make an unpacked extension with this id. FlowShip therefore trusts the development id only until `ids.json` has a store id, in debug builds, or when the user turns on the developer switch in Settings, Other agents, Connect (it is off by default). |
| Web Store id | Empty until the first upload. It goes in `extensions/chrome/ids.json`, in `store`. |

Why each permission is there is written in `extensions/chrome/permissions.json`. Paste those reasons into the Privacy tab (step 8).

## Try it on this Mac first (check 12.6)

1. Open FlowShip, go to Settings, Other agents, Connect, and click Connect Chrome. That writes FlowShip's connection file for Chrome, `~/Library/Application Support/Google/Chrome/NativeMessagingHosts/io.github.nealrau.flowship.json`.
2. Open Chrome, go to `chrome://extensions`, and turn on Developer mode (top right).
3. Click Load unpacked and choose the folder `extensions/chrome` in this repository. Chrome shows the id `gibhhbigkpclpjpanjagojaapjdibdkm`; if it shows another id, the `key` in the manifest was changed.
4. Click the FlowShip icon in Chrome's toolbar (use the puzzle piece menu to pin it) and click Allow on all sites. The popup should say it is connected to FlowShip.
5. In FlowShip, ask Flow to read the tab you have open. Flow should read it, and with Ghost mode on, Chrome should stay where it is.

## Upload to the Chrome Web Store

1. Run `node scripts/check-extension.mjs`. It must print that the extension is ready for the Web Store. Then run `node scripts/build-extension.mjs`. It writes `dist/extension/flowship-chrome-<version>.zip`.
2. Register as a Chrome Web Store developer at the Developer Dashboard, `https://chrome.google.com/webstore/devconsole`, with the Google account that will own the extension. Registration asks for a small one-time fee and for your contact email, which the store shows. Do this once.
3. In the Developer Dashboard, click Add new item, choose the `.zip` from step 1, and click Upload. If the manifest is valid you land on the item's page. The Package tab only shows the uploaded files.
4. Find the extension's id: it is the long string of 32 letters in the item's address in the dashboard, and the Item ID on the Package tab. Write it down. This is the Web Store id.
5. Make the app trust that id, and stop trusting the public development id in release builds. Open `extensions/chrome/ids.json` and put the id in `store`. Commit it, and release FlowShip as usual: the app writes both ids into Chrome's connection file, so Chrome lets the store version connect. (The store id is different from the development id because the store gives the extension its own key. If you would rather have one id, click View public key on the Package tab, copy the key onto one line, put it in `key` in `extensions/chrome/manifest.json`, set `development` in `ids.json` to the store id, and run `node scripts/check-extension.mjs` to confirm. The next zip then keeps the same id.)
6. Open the Store Listing tab. Fill in:
   - Description: the text below, up to the limit the form shows.
   - Category: Productivity. Language: English.
   - Store icon: the 128 by 128 PNG is already in the zip (`extensions/chrome/icons/icon-128.png`). The dashboard asks for it again if its field is empty.
   - Screenshots: at least 1, up to 5, each 1280 by 800 (or 640 by 400), full bleed, square corners. Take them on this Mac: the popup with the connected line, FlowShip's Settings, Other agents, Connect with Chrome connected, and Flow's reply after reading a page.
   - Small promo tile 440 by 280 and marquee promo tile 1400 by 560: optional.
7. Still on the Store Listing tab, set the Privacy policy link to `https://github.com/nealrau/flowship/blob/master/docs/privacy.md` if the form asks for it there.
8. Open the Privacy tab. The form asks for these, and the text to paste is in `extensions/chrome/permissions.json`:
   - Single purpose: the `singlePurpose` text.
   - Permission justification, one box per permission: `nativeMessaging`, `scripting`, `alarms`, and the all-websites access. Use the text under each name.
   - Remote code: choose "No, I am not using remote code". Say, if a box is offered, that every script is in the package.
   - Data usage: the extension collects nothing and sends nothing to its developer. Page text goes to the FlowShip app on the same computer, which sends it on to the AI model the user chose (their own provider key, or FlowShip's service on Premium); that is why website content is ticked below. Tick the data types the form lists that match what Flow can read from a page the user asked about (website content), and tick all three certification boxes.
   - Privacy policy URL: the link from step 7.
9. Open the Distribution tab. Choose free, all regions (or the ones you want), and Public, or Unlisted if you want to test the store version first. (Unlisted still needs review.)
10. Open the Test instructions tab and paste the reviewer note below. The extension does nothing without the FlowShip app, which runs only on a Mac, so the note says so and offers a screen recording.
11. Click Submit for Review and confirm. Leave the publish option on, or turn it off to publish by hand later (a reviewed item waits up to 30 days to be published, then returns to draft).
12. Wait for the review. Turn on the staged and reviewed emails on the Account page to hear about it. A new publisher can publish up to two extensions at first.
13. When it is live, copy its Chrome Web Store address (`https://chromewebstore.google.com/detail/<id>`). FlowShip builds the same address from `ids.json`, so there is nothing else to enter, and Settings, Other agents, Connect shows it.
14. Check it: remove the unpacked extension, install the store version, and repeat the five steps under "Try it on this Mac first". The popup should say it is connected.

To publish an update later: raise the app version (the extension's version follows it), run steps 1 and 3, and upload the new zip with Package, Upload new package.

## Text to paste

Summary (the manifest description, 132 characters at most):

> Lets Flow, the assistant in the FlowShip app on your Mac, work in Chrome. It talks only to FlowShip on this computer.

Description:

> FlowShip is a free, local assistant for your Mac. Flow is its assistant. With this extension, Flow can read the Chrome tab you ask about, press buttons, fill in fields you tell it to, and open pages, so it can do web tasks for you.
>
> The extension itself talks only to the FlowShip app on your computer, through Chrome's own connection to local apps. It makes no network requests and has no servers. When Flow works on a page you asked about, the text of that page goes to FlowShip, and FlowShip sends it on to the AI model you chose there: the provider of your own key, or FlowShip's service if you have a Premium plan. Password fields are never read.
>
> You decide what Flow can do. FlowShip asks you before anything risky, always asks before spending money, and never types into password fields. In Ghost mode Flow works in a background tab and Chrome stays where it is.
>
> You need the FlowShip app for Mac (Apple Silicon) to use this extension. After installing it, click its icon and choose Allow on all sites, then open FlowShip, go to Settings, Other agents, and click Connect Chrome.

Reviewer note for the Test instructions tab:

> This extension is the browser side of FlowShip, a Mac app (https://github.com/nealrau/flowship). It works only with that app running on macOS, through Chrome native messaging (host name io.github.nealrau.flowship), so it shows "FlowShip is not open" in its popup on any other setup. It makes no network requests and runs no remote code. A screen recording of it working with the app is at the link in the submission. Page text that Flow reads goes to the FlowShip app and from there to the AI model the user chose in the app (their own provider key, or FlowShip's service on Premium); the extension itself sends nothing anywhere else. Permissions: nativeMessaging to reach the local app; scripting to read and act on a page the user's task names; alarms to reconnect; all-websites access is optional and requested only when the user clicks Allow on all sites in the popup.

## What is not confirmed

These could not be settled from the documentation I could read, so check them in the dashboard as you go:

- The registration fee and the identity checks (a verified email, two-step verification) the dashboard asks for. Chrome's publishing page says only to register.
- The exact wording of the data usage boxes. The page names them, but its wording changes; the answer above (nothing collected by the developer, page text handled locally) is the intent.
- Whether the store keeps or removes a `key` in an uploaded manifest. The zip leaves it out, so the store assigns its own, and the two ids are told apart above.
- How the review treats an extension that needs a Mac app. A recording and the reviewer note are the best help I can offer; the review may still ask for more.
- Chrome on other systems and other Chromium browsers. FlowShip writes its connection file for Google Chrome on macOS only.
