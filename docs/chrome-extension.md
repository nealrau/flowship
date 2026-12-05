# FlowShip for Chrome

The FlowShip extension lets Flow read and work in your Chrome tabs. In Ghost mode Flow works in a background tab, so Chrome does not come forward and your typing stays yours. Flow's tasks get `browser_*` tools while the extension is connected.

This page is for people who use the extension. If you are the owner publishing it, see [chrome-web-store.md](chrome-web-store.md).

## Where it stands

The extension is not in the Chrome Web Store yet. Until it is, Chrome can connect only an unpacked copy that a developer loads from the `extensions/chrome` folder of this repository. Anyone can make a copy that Chrome treats as the same extension, because its key is public in the repository. So connect Chrome only while you are testing, and choose Disconnect when you are done. It is tested against a stand-in for Chrome. A hands-on try in real Chrome is still to be done, and it is not yet tried on Windows.

## Connect it

1. Open FlowShip, then Settings, Other agents, Connect.
2. Click Connect Chrome. FlowShip sets up the small file that lets Chrome start FlowShip's program.
3. In Chrome, open chrome://extensions, turn on Developer mode, click Load unpacked, and choose the `extensions/chrome` folder. (Once the extension is in the store, you add it from there instead.)
4. Click the extension's icon and choose Allow on all sites, so Flow can work on the pages you ask it to.
5. The card in FlowShip says Connected.

Click Disconnect to remove the file and stop. The switch "Also allow the developer copy" is for people who build the extension. Leave it off.

## What it does and does not do

- It talks only to FlowShip on your Mac, through Chrome's native messaging. It opens no port and makes no network requests.
- When Flow works on a page, the page's text goes to FlowShip, and FlowShip sends it on to the model you chose: your own provider key's, or Premium's. Premium runs on Claude Sonnet 5.5 and Claude Haiku 5.5 from Anthropic, or GPT-6.2 Sol and GPT-6 Luna from OpenAI. What a task sends goes through FlowShip's service to Anthropic (directly or through OpenRouter) or to OpenAI. Password fields are never read.
- It asks for three permissions when you install it: native messaging, scripting, and alarms. The access to all sites is optional, and you give it in step 4.

## What Flow asks before it acts

Every action follows your permission mode, the same as on the screen. On top of that:

- Flow opens without asking only an address that you typed or said, or a link that was on a page it read in the same task. An address that the model builds itself asks first.
- In Auto and Custom, Flow asks before it types into a page on a site you did not name or allow, and before a form goes to such a site.
- Flow asks before it changes a field that holds text it did not write.
- Flow never types into a password field or any other secret field.
- Spending money and installing software always wait for your OK.

The questions appear in the [approval queue](ghost-mode.md).
