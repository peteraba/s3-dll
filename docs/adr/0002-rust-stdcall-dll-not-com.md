# Plain Win32 Rust DLL, not a .NET COM object

The VFP 9 SP2 (32-bit) integration is a Rust `cdylib` for `i686-pc-windows-msvc` with `extern "system"` (`__stdcall`) exports, called through `DECLARE ... IN`. A .NET COM object would give VFP richer return types and `TRY/CATCH` errors. But it needs 32-bit `regasm` with admin rights on every client PC for every release. The Rust DLL is one file that you copy, with no registration, and the team already has experience with Rust DLLs. The cost is a string protocol: ANSI `char*` in and out, `ERROR: ` prefixed failures, and TSV for LIST.

## Considered Options

- .NET (C#) COM-visible class library: rejected because of the registration cost on each PC.
- Go `c-shared`: rejected because Go exports are `cdecl` and need a C `__stdcall` shim.
