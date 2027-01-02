# Office documents

This built-in plugin is packaged from `plugins/packages/buildin/docs_editor` and is disabled by default.

Enable Office documents in the current space. Open **Office documents** from the toolbox to edit independently, or from a chat's attachment menu to open a document in a tab linked to that conversation. Neither entry requires a bound workspace. The `office` tools are enabled by default with the plugin and can access documents opened for the same chat.

Choose **This device** or an online device to browse its storage, mounted folders and app files. The browser lists folders and `.docx`, `.pptx` and `.pdf` files. Remote documents use a separate working copy per editor under `OPERIT_CLEAN_ON_EXIT_DIR` on the viewing device. The host streams the file between devices and automatically cleans up the temporary files on exit. Saving checks the current source bytes before transferring the edited copy back to the original device and path. The device must be reachable and the destination writable. **Choose a file** uses the system picker to import a temporary copy. Saving that copy asks for a destination. Cancelling keeps edits unsaved.

With Office enabled, supported documents open in the collaborative editor by default. Use **Open with** on the tab to choose the built-in preview or another file application. The attachment picker and the file tree reuse the same Office tab for the same path in that chat. The editor accepts files up to 256 MiB and loads only the selected format. It reads files in ranges and stages ordinary saves in chunks under `OPERIT_CLEAN_ON_EXIT_DIR`. System picker exports require one complete Base64 value. Complex documents can require substantially more memory than their file size. The toolbar provides save status and, in a chat tab, the quote action.

## Editing together

Open the same file from Office on each connected device in the Space. The editors join automatically. The toolbar lists the other participants. Word shows their named carets and selections. PowerPoint and PDF show named pointers on the corresponding slide or page.

Office uses `@ToolPkg.route({ target: 0 })` to call the same Space package on each participating device. Both devices need the updated runtime (peer protocol 62) and Office enabled in the Space. Office keeps room membership, delivery and save coordination in the plugin main runtime. Core supplies a device-qualified identity for ordinary files and a shared identity for managed workspace, output and chat attachment replicas. Office checks the host before joining and saving. If a reachable device with execution permission fails to answer or devices report conflicting hosts, the operation stops. Joining also checks the saved file fingerprint. System picker imports have no persistent shared address and stay independent.

Word uses SuperDoc and Yjs to merge concurrent edits. PowerPoint uses Office Kit's three-way merge and displays conflicts when two people edit the same item. PDF shares annotations and form values. A late joiner receives the current edits, including unsaved ones. Save still writes to the original file and checks for changes made outside Office. Wait for storage sync when a managed replica has not received the latest save. Closing a document removes its cursor. After a connection loss reopen the file to join again.

## Editing controls

Documents support two-finger touch, Ctrl+wheel, trackpad pinch, zoom buttons and fit width. Word centers its pages in the pane and keeps fitting as the pane width changes, until a manual zoom is chosen. Zoom changes the view without marking the file as edited.

The quote button adds the selected text to the current conversation draft. Office supplies the names and IDs of this chat's open tabs to the chat prompt. `office:list` also lists the current tabs. Document text stays in the editor until it is read or quoted.

For a selected passage in the Word body, call `office:read` with `section` set to `selection`. Pass the returned `data.selection` as `selection`, along with the document `id` and new `text`, to `office:replace`. The single-use token tracks that range while the user moves the caret or edits elsewhere. Reading the selection again replaces the previous token. If the selected text changes, read it again before editing. For an exact, unique match, pass `expected`, `revision`, `id` and `text` to `office:replace`.

Use `office:edit` for structured changes and `office:script` for custom Word operations. A temporary AI label marks the latest edit in the document. The live working copy includes other participants' unsaved edits. Call `office:save` with the latest revision only when asked. Direct chat writes to a recognized open tab are blocked. External programs can still write files, so Office verifies the original content before publishing a save.

A Word script receives the live document API as `doc`. Await each operation and return a short JSON result. This example inserts a paragraph after the paragraph containing an exact text match.

```js
const match = await doc.query.match({
  select: { type: 'text', pattern: 'Project scope', caseSensitive: true },
  require: 'exactlyOne',
});
const inserted = await doc.create.paragraph({
  at: { kind: 'after', target: match.items[0].address },
  text: 'Add the updated scope here.',
}, { expectedRevision: match.evaluatedRevision });
if (!inserted.success) throw new Error(inserted.failure.message);
return { inserted: true };
```

Use `await doc.capabilities.get()` to discover supported operations. A script can apply one change at a time or submit an atomic plan through `doc.mutations.apply`. Earlier successful edits in a step-by-step script stay in the working copy if a later step fails.

- DOCX: paginated editing with SuperDoc, built-in formatting controls, headers and footers, and DOCX export. The tools can read the body, selected text, header/footer parts and embedded images. Find-and-replace targets exact text; duplicate matches require a zero-based `occurrence`. Image parts are returned in base64 chunks, not submitted automatically as vision inputs.
- PPTX: slide and shape editing via the Office Kit editor. Read `body`, `shapes:<zero-based index>` or `tools` for the supported structured commands.
- PDF: offline rendering, text selection and extraction, annotations, and supported form filling. The tool creates notes; it does not rewrite text painted into an existing page. This is not an OCR engine.

Legacy `.doc` / `.ppt` files and exact rendering parity for every Office feature are not supported. Font availability affects layout. Save fails rather than silently overwriting a file changed by another editor or tool.

Build with `pnpm install --frozen-lockfile` and `pnpm pack:toolpkg`.
