# Descriptions are sidecar objects, not object metadata

Each document's description is stored as a separate object named `<stored name>.description` next to the document. S3/R2 user metadata is capped at 2 KB, but descriptions can reach 100 KB, so metadata cannot hold them. Changing this later means migrating every stored description. Because of this, uploads of files ending in `.description` are rejected, and LIST ignores description objects that have no document.
