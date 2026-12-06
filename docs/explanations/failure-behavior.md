# Failure behavior

Because nats-server runs inside your process, some failure modes differ from running it as a child process.

- A fatal server error never exits your process. During `start()` it comes back as the `Err`, immediately, instead of waiting out the ready timeout. After start, the server stops, `is_running()` turns false, and `fatal_error()` returns the message.
- A Go panic inside nats-server aborts the whole process. Go cannot recover a panic raised on another goroutine.
- The Go runtime installs handlers for SIGSEGV, SIGBUS, SIGFPE and SIGPIPE at startup. A Rust stack overflow then dies without Rust's "has overflowed its stack" message. Crash reporters that install signal handlers must use `SA_ONSTACK` and chain to the previous handler. SIGINT, SIGTERM and other asynchronous signals are left to your program.
- Do not `fork()` without `exec`. The Go runtime does not survive in the child.
- Only one Go `c-archive` should be linked into a binary.
