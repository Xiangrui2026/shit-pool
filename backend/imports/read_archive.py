"""Read ZIP, 7z or RAR from stdin and return length-prefixed files on stdout."""

import ctypes as c
import os
import stat
import struct
import sys


def bind(library, name, result, *args):
    function = getattr(library, "archive_" + name)
    function.restype = result
    function.argtypes = args
    return function


def read_archive():
    max_upload, max_expanded = map(int, sys.argv[1:3])
    if os.name != "nt":
        import resource

        resource.setrlimit(resource.RLIMIT_AS, (224 << 20, 224 << 20))
        resource.setrlimit(resource.RLIMIT_CPU, (45, 45))
        output_limit = max_expanded + (4 << 20)
        resource.setrlimit(resource.RLIMIT_FSIZE, (output_limit, output_limit))
    # Windows 11 ships libarchive behind its tar implementation.
    library = c.CDLL("archiveint.dll" if os.name == "nt" else "libarchive.so.13")
    ptr, integer, size = c.c_void_p, c.c_int, c.c_size_t
    create = bind(library, "read_new", ptr)
    free = bind(library, "read_free", integer, ptr)
    open_fd = bind(library, "read_open_fd", integer, ptr, integer, size)
    next_entry = bind(library, "read_next_header", integer, ptr, c.POINTER(ptr))
    pathname = bind(library, "entry_pathname_utf8", c.c_char_p, ptr)
    filetype = bind(library, "entry_filetype", c.c_uint, ptr)
    hardlink = bind(library, "entry_hardlink", ptr, ptr)
    encrypted = bind(library, "entry_is_encrypted", integer, ptr)
    entry_size = bind(library, "entry_size", c.c_int64, ptr)
    read_data = bind(library, "read_data", c.c_ssize_t, ptr, ptr, size)

    fd = sys.stdin.fileno()
    if os.fstat(fd).st_size > max_upload:
        raise ValueError("archive_too_large")
    archive = create()
    if not archive:
        raise RuntimeError("archive_reader_unavailable")
    try:
        for fmt in ("zip", "7zip", "rar", "rar5"):
            if bind(library, "read_support_format_" + fmt, integer, ptr)(archive) != 0:
                raise RuntimeError("archive_reader_unavailable")
        if open_fd(archive, fd, 65536) != 0:
            raise ValueError("invalid_archive")

        entry = ptr()
        total = 0
        count = 0
        buffer = c.create_string_buffer(65536)
        output = sys.stdout.buffer
        while True:
            status = next_entry(archive, c.byref(entry))
            if status == 1:  # ARCHIVE_EOF
                break
            if status != 0:
                raise ValueError("invalid_archive")
            count += 1
            if count > 2400:
                raise ValueError("too_many_archive_entries")
            kind = filetype(entry)
            if hardlink(entry) or encrypted(entry) > 0 or kind not in (stat.S_IFDIR, stat.S_IFREG):
                raise ValueError("unsupported_archive_entry")
            name = pathname(entry)
            if not name or len(name) > 2048:
                raise ValueError("invalid_archive_path")
            length = entry_size(entry)
            if kind == stat.S_IFDIR:
                if length != 0:
                    raise ValueError("invalid_archive")
                continue
            if length < 0 or length > 8 << 20 or total + length > max_expanded:
                raise ValueError("expanded_archive_too_large")
            total += length

            output.write(struct.pack(">II", len(name), length))
            output.write(name)
            remaining = length
            while True:
                count_read = read_data(archive, buffer, min(len(buffer), remaining + 1))
                if count_read < 0 or count_read > remaining:
                    raise ValueError("invalid_archive")
                if count_read == 0:
                    if remaining:
                        raise ValueError("invalid_archive")
                    break
                output.write(buffer.raw[:count_read])
                remaining -= count_read
    finally:
        free(archive)


if __name__ == "__main__":
    try:
        read_archive()
    except (ValueError, RuntimeError) as error:
        sys.stderr.write(str(error))
        sys.exit(2)
