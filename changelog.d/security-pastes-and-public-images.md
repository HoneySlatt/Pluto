- A paste into the desktop client's terminal can no longer end the terminal's bracketed paste
  early and have the shell run what follows it: the pasted text loses its escape characters.
- A large paste attached to a message is no longer written to a temporary file left readable by
  the machine's other users; it stays in memory until it is uploaded.
- An image or a link icon that loads without a click, on the desktop or the phone, is no longer
  read past 40 MiB, the most the client decodes. Every download has one time limit for the
  whole of it, rather than one per read that a slow server could stretch forever.
