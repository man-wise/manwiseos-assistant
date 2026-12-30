# ui

Small text UI (TUI) on the machine's screen, so a person can take control.

- Shows what the assistant is doing (transcript, current task, tool calls).
- "Take control" pauses the assistant: it stops running tools until control is given back.
- Gives the person a shell and lets them approve or cancel pending actions.

Runs in the console, with no graphics stack, to keep the OS small.
