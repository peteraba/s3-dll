# Document Store

Documents with human-written notes, kept in an S3-compatible bucket and used from a Visual FoxPro application.

## Language

**Category**:
The required first-level folder that a document belongs to.
_Avoid_: First level, directory, prefix

**Subcategory**:
An optional second-level folder inside a category. Two subcategories with the same name in different categories are different folders.
_Avoid_: Second level, subdirectory

**Document**:
A file kept in the store.
_Avoid_: Upload, object, attachment

**Description**:
The human-readable notes that belong to one document. A document with no description has an empty description.
_Avoid_: Notes, message, comment

**Stored name**:
The base file name of a document in the store. It is unique in the whole store, ignoring case.
_Avoid_: Filename, key

**Document path**:
The full address of a document: its category, its subcategory if it has one, and its stored name.
_Avoid_: Key, full path, server path

**Credentials**:
The connection details the caller gives with each call to reach and authenticate to the store.
_Avoid_: Config, connection string, settings
