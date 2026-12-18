# Lessons

"Hey Flow, teach me what polyatomic ions are." Flow opens a window, says the first idea, and teaches on one long board: it writes, draws with a pencil, builds 3D models you can turn, and points at the part it is talking about. You can interrupt at any moment with a question.

Lessons replaced Drawings (arrows and circles Flow drew over other apps).

## How it fits together

| Part | Where | Job |
|---|---|---|
| Intent | `crates/flowship-core/src/lesson.rs` | Decides from the words alone whether a request is a lesson, and its topic. No model call. |
| Engine | `apps/desktop/src-tauri/src/lesson/` | The lesson window, the conversation with the model, reading its lines as they stream, checking them, voice, stop. |
| Board | `apps/desktop/src/lesson/` | Plays the lines: layout, pencil, handwriting, equations, marks, the ask box. Route `#/lesson`. |
| Models | `apps/desktop/src/lesson/models/` | 3D models and the chemistry behind them. Loaded on first use. |

The protocol is `apps/desktop/src/lesson/ops.ts`. The model writes one JSON object a line, as plain text. It was chosen over tool calls for three reasons: one request teaches the whole turn (no round trip per drawing), each line can be shown the moment it is whole, and it works the same on every provider FlowShip supports.

## Who decides what

The model decides what to teach and which medium suits it. The app decides geometry, layout, handwriting, timing and colors. The model never gives 3D coordinates for a molecule: the app counts valence electrons, places lone pairs and bonds, and lets electron groups repel each other, so the shape and the angle are computed. An unreadable line is dropped and the lesson goes on.

## Timing

A `say` starts a beat. The visual lines after it belong to that beat. The page starts drawing as the words start. The next beat starts when the words have been said (or, with voice off, when there has been time to read them) and the drawing is done. The page is the clock: it asks the app to say a line (`lesson_say`) and the call returns when the line has been said.

## Interrupting

Typing in the window, or talking to Flow while the lesson is in front, ends the model's reply, the voice and the pencil at once. The learner's words and how far the lesson had got go into the same conversation, and Flow goes on from there on the same board.

## Stopping

Stop, Esc twice, the emergency stop and closing the window all end in `lesson::halt`: the request is dropped (its connection closes), the voice stops, the page cancels its timeline, pauses the models and lets go of the GPU.
