<?php
// The HTTP server of the curl recorders: it answers by path, in child
// processes. php2rs_compatibility_tools::curl's tests/server.rs is the same server in Rust.

/// Starts the server; gives its port.
function start_server(): int
{
    $server = stream_socket_server('tcp://127.0.0.1:0');
    $port = (int) substr(strrchr(stream_socket_get_name($server, false), ':'), 1);
    $child = pcntl_fork();
    if (0 === $child) {
        while ($connection = @stream_socket_accept($server, 300)) {
            if (0 === pcntl_fork()) {
                while (answer($connection)) {
                }
                exit;
            }
            fclose($connection);
        }
        exit;
    }
    register_shutdown_function(static fn () => posix_kill($child, \SIGKILL));

    return $port;
}

/// Answers one request; false when the connection ends.
function answer($connection): bool
{
    $head = '';
    while (!str_ends_with($head, "\r\n\r\n")) {
        $line = fgets($connection);
        if (false === $line) {
            return false;
        }
        $head .= $line;
    }
    if (false !== stripos($head, 'expect: 100-continue')) {
        fwrite($connection, "HTTP/1.1 100 Continue\r\n\r\n");
    }
    $body = '';
    if (preg_match('/^content-length: (\d+)/mi', $head, $m)) {
        $body = read_bytes($connection, (int) $m[1]);
    } elseif (false !== stripos($head, 'transfer-encoding: chunked')) {
        while (($length = hexdec(trim(fgets($connection)))) > 0) {
            $body .= substr(read_bytes($connection, $length + 2), 0, -2);
        }
        fgets($connection);
    }
    $ok = static fn (string $headers, string $body) => "HTTP/1.1 200 OK\r\n{$headers}Content-Length: ".\strlen($body)."\r\n\r\n$body";
    switch (explode(' ', $head)[1]) {
        case '/echo':
            fwrite($connection, $ok("X-A: 1\r\nContent-Type: text/plain\r\n", $head.$body));
            break;
        case '/redirect':
            fwrite($connection, "HTTP/1.1 302 Found\r\nLocation: /ok\r\nContent-Length: 0\r\n\r\n");
            break;
        case '/redirect307':
            fwrite($connection, "HTTP/1.1 307 T\r\nLocation: /echo\r\nContent-Length: 0\r\n\r\n");
            break;
        case '/404':
            fwrite($connection, "HTTP/1.1 404 Not Found\r\nContent-Length: 4\r\n\r\nnope");
            break;
        case '/cookie':
            fwrite($connection, $ok("Set-Cookie: a=b; path=/\r\n", ''));
            break;
        case '/short':
            fwrite($connection, "HTTP/1.1 200 OK\r\nContent-Length: 50\r\n\r\nabc");

            return false;
        case '/close':
            return false;
        case '/chunks':
            fwrite($connection, "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n");
            foreach (['one', 'two', 'three'] as $part) {
                fwrite($connection, dechex(\strlen($part))."\r\n$part\r\n");
                usleep(50000);
            }
            fwrite($connection, "0\r\n\r\n");
            break;
        case '/slow':
            usleep(600000);
            fwrite($connection, $ok('', 'slow'));
            break;
        default:
            fwrite($connection, $ok("X-A: 1\r\n", 'ok'));
    }

    return true;
}

function read_bytes($connection, int $length): string
{
    $bytes = '';
    while (\strlen($bytes) < $length && '' !== ($read = (string) fread($connection, $length - \strlen($bytes)))) {
        $bytes .= $read;
    }

    return $bytes;
}
