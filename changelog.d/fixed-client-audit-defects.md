- Zooming into an image larger than 8,192 pixels a side no longer crashes the desktop client: it
  is shown at the largest size the GPU takes.
- Switching threads, quitting or a crash while a queued message is open in the composer no
  longer swaps or overwrites the threads' drafts, and the stash waits for that edit to end
  rather than losing the prompt restored into it.
- The terminal no longer slows down while the pointer rests on a very long line.
- The first emoji of a project icon no longer freezes the interface while the disk answers; it
  appears a moment later.
- An answer from a server larger than the client's limit now fails, on the desktop and the
  phone, rather than being taken cut.
