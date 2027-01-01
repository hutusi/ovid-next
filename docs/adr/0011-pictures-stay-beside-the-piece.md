# ADR 0011: Pictures are files beside the piece, and go where it goes

**Status:** Accepted
**Date:** 2027-01

## Context

Markdown has only the address of a picture. Something has to decide where the file
of one that is pasted goes, and what happens to it when the piece moves. In the first
Ovid and on Amytis sites, pictures are in a folder beside the post.

One folder for the pictures of all pieces would spare the moving. But then the
address in a piece depends on how deep its folder is, and a piece that is copied out
of the library leaves its pictures behind.

## Decision

- A pasted or dropped picture gets a file in `images`, in the folder of the piece. One
  that is already in that folder, or below it, stays where it is.
- Ovid never writes one picture over another, and doesn't keep the same one twice.
- When Ovid moves a piece to another folder, the pictures in its own folder and below
  go along, so that the text needn't change. They are copied before the piece moves,
  and taken out of the old folder after it.
- Ovid takes away only what it has just copied, and looks again right before: the same
  picture has to be in the new folder, no link may be on the way to the old one, and
  no piece in the library and no open page may show that. In doubt there is one picture
  too many, never one too few.
- Undo is the same move the other way round. A picture that is in both folders by then
  stays in both.
- If the other folder has a different picture at that address, the piece stays where
  it is, and the writer is told why.
- Ovid deletes no picture otherwise. One that is taken off the page, or whose piece
  goes to the Trash, stays in its folder.

## Consequences

- A folder can be copied or put in Git with everything that its pieces show.
- Pictures that no piece shows any more pile up. Finding those needs a look at all
  pieces, and is left for a day on which somebody asks for it.
- Ovid knows what its pieces show, and nothing else. If the page of a website uses a
  picture too, or a piece has a plain link to it, it isn't found there any more.
- Only pictures of the kinds that Ovid shows go along. A video stays, and so does a
  picture in a format like AVIF.
- Two new pieces that begin with a picture are both called "Untitled", and so are
  their pictures. If they are in different folders, one can't be moved to the other
  before its picture has another name.
