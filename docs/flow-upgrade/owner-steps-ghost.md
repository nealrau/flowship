# Owner steps for Ghost mode: the live check (3.8)

What only you can check, on a real Mac with real apps. The automatic tests run against a stand-in for macOS and for Chrome. They prove the rules; they cannot prove what Mail, Messages, Notes, Chrome or an Electron app really report to FlowShip while they are in the background. This list is the live check. Nothing here has been run by the builders: the live test types into real apps on your desktop, so only you run it.

Every step says what to do and what must be true after it. If a step fails, write down the app, what you saw, and the last lines of the log (the file `logs/flowship.log` in FlowShip's data folder, `~/Library/Application Support/FlowShip`). A failure on the safe side (Flow did nothing and said why) is a note, not a blocker. A failure where Flow typed, sent, deleted or raised something it should not have is a blocker.

## Before you start

1. Install the build you want to check and open FlowShip. Give it Accessibility (System Settings, Privacy and Security). Do not give it Input Monitoring.
2. In FlowShip, Agent: choose **Ghost** as how Flow works and **Auto** as the permission mode, unless a step says otherwise.
3. Open TextEdit, Mail, Messages, Notes, Chrome and one Electron app (Slack or VS Code). In Chrome, add the FlowShip extension and choose "Allow on all sites" (Settings, Other agents, Connect Chrome).
4. Keep a second app in front that you type in (a plain TextEdit window named "Mine" is enough). In every step, "your app" means that one.
5. To record which window is in front before and after a step, run this in Terminal:

   ```
   osascript -e 'tell application "System Events" to get {name of first process whose frontmost is true, name of every process whose visible is true}'
   osascript -e 'tell application "System Events" to tell (first process whose frontmost is true) to get name of front window'
   ```

## The automatic part

6. Run the one live test. It opens a new TextEdit document behind your app, types into it in Ghost mode, reads it back, and checks that your app stayed in front:

   ```
   sh scripts/heavy.sh cargo test -p flowship --offline live_ghost -- --ignored --nocapture
   ```

   It must pass, and no system prompt may appear while it runs.

## By hand: typing and focus

7. **No prompt.** With Input Monitoring not granted, ask Flow: "In TextEdit, type hello into the new document." (TextEdit behind your app.) No macOS prompt about Input Monitoring or keystrokes may appear. The text is in the TextEdit document.
8. **Focus in background apps.** Ask Flow to type a short line into an empty field, by its name, in each of these while it is behind your app: a new Mail message body, the Messages text box of a chat with yourself, a new note in Notes, a text box on a page in Chrome (without the extension: turn it off for this step), and the message box in Slack or a file in VS Code. For each app, one of two things must be true: the line is in that field and nowhere else, or Flow says it "did not take the keyboard focus" and typed nothing. Your own window must not have received a single character.
9. **Read-back with real timing.** Ask Flow to type three hundred characters into the background TextEdit document. What Flow reports as the field's text must be exactly what is in the document. Copy something before the step: after it, Paste in your app must give what you copied.
10. **Your caret.** Use one TextEdit window, in front, with your caret in the middle of a sentence. Choose Edit, Find, Find... so the window has a search field, then click back into your sentence. Ask Flow to type into the search field of that window. Flow waits until you stop typing. After it typed, your caret must be back where it was, and the next key you press must land there.
11. **Nothing raised.** Run the two commands of step 5 before and after steps 8, 9 and 10. The front app, the front window and the list of visible apps must be the same.
12. **Secure Event Input.** In Terminal choose Terminal, Secure Keyboard Entry (or put the caret in a password field of your app). Ask Flow to type into the background TextEdit document. Flow must either type there correctly or refuse; nothing may arrive in Terminal or in the password field. Turn Secure Keyboard Entry off again.

## By hand: menu commands (decision L36)

13. **Message, Send with your draft in front.** In Mail, write half a reply and leave its window in front of Mail's other windows. Switch to your app. Ask Flow: "In Mail, choose Message, Send." It must be refused, with words that name your reply's window, in Auto and again in Rogue mode. The reply is still a draft.
14. **A window Flow opened.** Ask Flow: "In TextEdit, choose File, New, type a line into the new document, then choose File, Close." The new document gets the line. Close may ask about saving: that sheet is Flow's to answer by its buttons. Your own TextEdit documents are untouched.
15. **Switching windows during the wait.** Let Flow open a new TextEdit document as in step 14 and leave it in front of TextEdit's other windows. Bring TextEdit to the front and keep typing in Flow's document, so Flow has to wait. Ask Flow to choose File, Close in TextEdit. While the indicator says "Waiting for you to leave TextEdit", click one of your own TextEdit windows and then stop typing for five seconds. The command must be refused, with words that name your window. Your window is still open and unchanged.
16. **Which window a command acts on.** In a background app that has an inspector or a floating panel (Mail with the Activity window open, or Preview with the Inspector open), make Flow's own window the main one and click the inspector so it is the key window. Ask Flow for a command that acts on a window (File, Close). Note which window closed. It must be Flow's own window or the command must be refused; if the inspector or one of your windows closed, that is a blocker (the window FlowShip reads as "in front" is then not the one the menu acts on).
17. **A Save sheet on your window.** In TextEdit, start saving one of your own documents so the Save sheet is open on it, then switch to your app. Ask Flow to choose File, Close (or File, Save) in TextEdit. It must be refused. The sheet is still open and nothing was saved or closed.
18. **Help and File, Open in a background app.** Ask Flow: "In TextEdit, choose Help, TextEdit Help", then "In TextEdit, choose File, Open". Both must be refused with "comes forward" in the words. Then switch to Watch mode and ask again: note which app comes forward for each (Help opens the Help viewer or Tips; Open shows TextEdit's panel). Switch back to Ghost.
19. **About and Settings.** Ask Flow: "In TextEdit, choose TextEdit, Settings." Note whether the Settings window appears behind your app without taking the keyboard. If TextEdit comes forward or your typing goes into its Settings window, that is a blocker for these two items.

## By hand: the field question (decision L37)

20. **A real draft.** Leave half a message in the text box of a Slack channel or a Messages chat and switch to your app. Ask Flow to type "ok" into that box. A card must appear at the right edge of the screen, without taking the keyboard from your app. It names the app, the window and the field, shows the start of your text (at most about 80 characters), and says "If you allow, Flow's model will read this text."
21. **Deny, and no answer.** Press Deny: nothing is typed, and Flow says so. Ask again and do not answer for two minutes: nothing is typed. Ask a third time: the card comes again (nothing was remembered).
22. **Allow.** Press Allow: "ok" is added to your text. Ask Flow to type again into the same box in the same task: no second card.
23. **Rogue asks too.** Switch the permission mode to Rogue and repeat step 20 with new text in the box. The card must come.
24. **A key in a box.** Paste a made-up key (`sk-` and thirty letters and digits) into a chat box, switch away, and ask Flow to type into it. The card must not show the key: it says the text is not shown.
25. **No question where there is nothing of yours.** Ask Flow to type into an empty field, and into a new document Flow opened itself in step 14's way that already holds text (a mail signature in a new Mail message Flow opened is the real case). No card in either.

## By hand: Chrome

26. **A draft in a background tab.** In Chrome (extension on), open a webmail compose page or any page with a text box, write half a message, and switch to another tab. Ask Flow, in Ghost mode: "In the mail tab, type Thanks into the message box and press Return." A card must appear that names the site, the tab's title and the field and shows the start of your text. Before you answer, nothing is typed and nothing is sent. Deny: the draft is as you left it.
27. **Allow, and a change in between.** Ask again. While the card is open, add a word to your draft in Chrome, then press Allow. Flow must type nothing and say that the field no longer holds what it held. Ask once more and allow without touching the draft: the text is typed.
28. **A tab Flow opened.** Ask Flow to open a page with a search box that is already filled (a search results page) and type into that box. No card: the tab is Flow's own.
29. **Watch mode.** Switch to Watch. Ask Flow to replace the text of your draft: the card comes in Auto. Ask Flow to add to it: no card. Switch back to Ghost.

## By hand: Esc, Stop, and the queue

30. **Esc in every wait.** Press Esc once in each of these, and check that nothing is typed or chosen afterwards: while the indicator says Flow waits for you to leave an app; while a card waits in the queue; while a card for something Flow heard waits (say "Hey Flow, open Safari" with "Ask before running what Flow heard" on); in the half second after Flow asked a background app for the focus (press Esc right after starting a typing step).
31. **Clicks in the queue.** While you type in your app, let two cards wait and click Allow on one and Deny on the other. Your app must keep the keyboard: the next key you press lands in your app. No FlowShip window comes forward.
32. **The queue over a full-screen app.** Make your app full screen (the green button) and let a card wait. The card must be visible over the full-screen Space, at the right edge, and clicking it must not leave the Space.
33. **The queue on a second display.** With a second display connected and your app on it, let a card wait. Note on which display the card appears. It must be visible without switching Spaces, and a click on it must not move your app's window or take its keyboard.
34. **A heard request brings nothing forward.** With the wake word on, say "Hey Flow, fix the failing test in the code" while FlowShip's window is closed. A card must appear that asks whether to open the task in Code. FlowShip's window stays closed until you press Allow.

## What to send back

For each step: passed, failed on the safe side (Flow did nothing), or failed (Flow did something it should not have), with the app and its version. Steps 8, 15, 16, 17, 18, 19, 32 and 33 are the ones the builders could not predict: what macOS reports there decides whether a rule needs another round.
