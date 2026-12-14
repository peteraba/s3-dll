# s3dll for Visual FoxPro 9

`s3dll.dll` stores documents and their descriptions in an S3 or Cloudflare R2 bucket.
It is a 32-bit Win32 DLL for Windows 10 or later. It needs no registration and no runtime install. Copy it next to the application.

## Setup

```foxpro
SET PROCEDURE TO s3dll.prg ADDITIVE
S3Init("C:\MyApp\s3dll.dll")
lcCreds = "endpoint=https://<account>.r2.cloudflarestorage.com;bucket=<bucket>;key=<access key>;secret=<secret>;region=auto"
```

`endpoint` is only the server address, with no bucket name after it. `region` is optional (default `auto`, correct for R2). For AWS S3 use e.g. `region=eu-central-1` and
`endpoint=https://s3.eu-central-1.amazonaws.com`. Give users a read-only key and admins a read-write key. Values must not contain `;`.

## Functions

Every function returns a string. A failure starts with `ERROR: ` (test with `S3IsError()`).

| Call | Success result |
|---|---|
| `S3Upload(cLocalFile, cDescription, cCategory, cSubcategory, lcCreds)` | The document path, e.g. `A/3/report (2).pdf` |
| `S3List(cCategory, cSubcategory, lcCreds)` | Rows, see below. Empty string if there are no documents. A result over 16 MB gives `ERROR: result too large`. |
| `S3Download(cDocumentPath, cTargetDir, lcCreds)` | `OK` |
| `S3Delete(cDocumentPath, lcCreds)` | `OK`. A document that does not exist gives `ERROR: not found: ...` |

- `cSubcategory` may be `""`. `S3List("A", "3", ...)` returns the documents in `A` **and** in `A/3`.
- Stored names are unique in the whole bucket (case is ignored). If the name is taken, the upload adds ` (2)`, ` (3)`, ...
  before the extension. Use the returned path, not the local file name.
- Files whose names end in `.description` cannot be uploaded.
- `S3Download` saves to `cTargetDir` + the stored name and replaces a file with that name. The directory must exist.
- Category, subcategory and file names must be valid Windows names: no `/ \ : * ? " < > |`, no leading or trailing space, no trailing `.`, and not `CON`, `NUL`, `COM1` and so on. A file name can have at most 243 bytes (about 240 characters; accented characters count as 2).
- Only one admin should upload at a time. Two uploads of the same file name at the same moment can both keep that name.

## LIST rows

Rows end with CR LF. Fields are separated by TAB:

```
path <TAB> uploaded (YYYY-MM-DD HH:MM:SS, UTC) <TAB> size in bytes <TAB> description
```

In the description, TAB is written as `\t`, a line break as `\n` and `\` as `\\`.
`S3ListCursor(cCategory, cSubcategory, lcCreds, "curDocs")` returns `OK` or the `ERROR: ...` text. It closes `curDocs` if it is open, creates the cursor `curDocs (path M, uploaded T, size N(15), descr M)`, fills it and reverses the escaping. `uploaded` is in UTC. It also selects the cursor's work area.
`S3Unescape(cText)` reverses the escaping of one description, if you parse `S3List` yourself.

## Notes

- Calls block until they finish. In LIST and DELETE, each request to the server stops after 10 seconds. A download that stalls stops after 30 seconds without data. An upload that stalls can wait until Windows closes the connection. Failed calls are not retried.
- Text is converted with the Windows ANSI code page of the PC, so accented names work. A character that the PC's code page does not have shows as `?`. That PC cannot download or delete such a document; use a PC with the right code page.
- Files larger than 8 MB are uploaded in 8 MB parts, so memory use stays small. The largest possible file is about 78 GB.
  If such an upload is cut off, unfinished parts can stay in the bucket. Add a bucket lifecycle rule that aborts incomplete multipart uploads after 1 day.
- Each call needs internet access to the endpoint over HTTPS. The DLL uses Windows' own TLS and certificate store.

## Test checklist (please report results)

1. `S3Init` runs with no error.
2. Upload a file with an accented name (e.g. `szerződés.pdf`) and a multi-line description. Check the returned path.
3. Upload the same file again. The result must end in ` (2).pdf`.
4. `S3ListCursor` shows both rows with the correct description, date and size.
5. Download one to an existing folder. Open the file.
6. Delete both. `S3List` returns an empty string.
7. Call `S3List("", "", lcCreds)`. The result must start with `ERROR: `.
8. Call `S3ListCursor` twice in a row with the same alias. Both calls must return `OK`.
9. Upload a file with an empty description, and one with a description that contains a TAB and a `\`. Check both in `S3ListCursor`.
10. Upload and download a file larger than 8 MB. Compare it with the original.
11. Call `S3Delete` for a path that does not exist. The result must start with `ERROR: not found`.
