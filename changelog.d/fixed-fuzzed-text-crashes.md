- The desktop client no longer crashes on a prompt where a citation's link holds a context
  reference, pasted or opened from a `pluto://` link.
- The desktop client and the phone no longer overflow their stack on an agent's command nesting
  thousands of `sh -c`, nor miscount the lines of a diff whose hunk starts near the largest line
  number.
- A snooze for an amount past the dates the client can hold no longer crashes it; it is refused
  as a past time is.
- The desktop client no longer crashes on a prompt holding a Nerd Font icon from the private use
  range its composer marks chips with; the icon is kept.
- A terminal pane one column wide no longer crashes the desktop client on a wide character.
