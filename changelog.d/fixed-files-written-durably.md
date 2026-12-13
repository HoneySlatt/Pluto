- The desktop client's settings, drafts, stash, thread visits, window size and layout, and the
  phone's settings, are flushed to the disk before they replace the old file, so a power loss
  leaves the old file or the new one whole.
- A file the client cannot write is now said in a toast, on the desktop and the phone, rather
  than the change being lost unseen. The desktop writes them off the interface's thread, which
  no longer waits on the disk for its settings, stash or visits.
