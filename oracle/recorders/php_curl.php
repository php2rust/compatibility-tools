<?php
// Runs the scripts of php_curl_cases.json with PHP's curl extension and
// prints what every step gives. php2rs_compatibility_tools::curl's tests/replay.rs runs the same
// scripts and describes them there.
//
// Run on PHP 8.4.27 with curl-sys's libcurl 8.22.0 (curl.Dockerfile).

error_reporting(\E_ALL);
require __DIR__.'/lib/curl_server.php';

/// An object with a callback that a script describes.
final class Callback
{
    private int $calls = 0;

    public function __construct(private array $does, private Script $script)
    {
    }

    public function __invoke(mixed ...$arguments): mixed
    {
        return $this->other(...$arguments);
    }

    public function other(mixed ...$arguments): mixed
    {
        $call = $this->calls++;
        if (!($this->does['silent'] ?? false)) {
            $this->script->log[] = array_map($this->script->describe(...), $arguments);
        }
        if (0 === $call) {
            foreach ($this->does['steps'] ?? [] as $step) {
                $this->script->log[] = $this->script->step($step);
            }
        }
        if (isset($this->does['throws'])) {
            throw new RuntimeException($this->does['throws'].$call);
        }
        if (isset($this->does['each'])) {
            return $this->script->value($this->does['each'][$call] ?? null);
        }
        if (isset($this->does['repeat'])) {
            return str_repeat('z', end($arguments) + $this->does['repeat']);
        }
        if (\array_key_exists('returns', $this->does)) {
            return $this->script->value($this->does['returns']);
        }

        return \strlen(end($arguments));
    }
}

final class Text
{
    public function __construct(private string $text)
    {
    }

    public function __toString(): string
    {
        return $this->text;
    }
}

final class Script
{
    public array $log = [];
    private array $variables = [];
    private array $errors = [];

    public function __construct(private int $port)
    {
    }

    public function error(int $level, string $message): bool
    {
        $this->errors[] = [$level, $this->mask($message)];

        return true;
    }

    /// Runs `["variable=function", argument...]`.
    public function step(array $step): array
    {
        [$variable, $function] = str_contains($step[0], '=') ? explode('=', $step[0]) : ['', $step[0]];
        $outcome = [];
        $log = $this->log;
        $errors = $this->errors;
        $this->log = $this->errors = [];
        try {
            $arguments = array_map($this->value(...), \array_slice($step, 1));
            $out = null;
            $result = match ($function) {
                'curl_multi_exec', 'curl_multi_info_read' => $function($arguments[0], $out),
                'contents' => rewind($arguments[0]) ? stream_get_contents($arguments[0]) : null,
                'same' => $arguments[0] === $arguments[1],
                'state' => [curl_errno($arguments[0]), curl_error($arguments[0])],
                'info' => $this->info(curl_getinfo($arguments[0])),
                'each_info' => $this->info($this->each_info($arguments[0])),
                'run' => $this->run($arguments[0]),
                'infos' => $this->infos($arguments[0]),
                'unset' => $this->unset($step[1]),
                default => $function(...$arguments),
            };
            if ('' !== $variable) {
                $this->variables[$variable] = $result;
            }
            $outcome['result'] = $this->describe($result);
        } catch (Throwable $e) {
            $outcome['throws'] = $this->thrown($e);
        }
        if (\in_array($function, ['curl_multi_exec', 'curl_multi_info_read'], true)) {
            $outcome['out'] = $out;
        }
        if ($this->log) {
            $outcome['log'] = $this->log;
        }
        if ($this->errors) {
            $outcome['errors'] = $this->errors;
        }
        $this->log = $log;
        $this->errors = $errors;

        return $outcome;
    }

    private function unset(string $name): void
    {
        unset($this->variables[substr($name, 1)]);
    }

    /// Runs the transfers of a multi handle to their end.
    private function run(CurlMultiHandle $multi): array
    {
        $thrown = [];
        do {
            $code = $running = null;
            try {
                $code = curl_multi_exec($multi, $running);
                curl_multi_select($multi, 0.02);
            } catch (Throwable $e) {
                $thrown[] = [$e->getMessage(), $running];
            }
        } while ($running);

        return [$code, $thrown];
    }

    /// All messages of a multi handle, by the name of their handle.
    private function infos(CurlMultiHandle $multi): array
    {
        $infos = [];
        while ($info = curl_multi_info_read($multi, $queued)) {
            $infos[] = [array_search($info['handle'], $this->variables, true), $info['msg'], $info['result'], $queued];
        }
        // The order is the order in which the server answered
        $queued = array_column($infos, 3);
        sort($infos);

        return [array_map(static fn ($info) => \array_slice($info, 0, 3), $infos), $queued];
    }

    private function each_info(CurlHandle $handle): array
    {
        $infos = [];
        foreach (get_defined_constants(true)['curl'] as $name => $value) {
            if (str_starts_with($name, 'CURLINFO_')) {
                $infos[$name] = curl_getinfo($handle, $value);
            }
        }
        ksort($infos);

        return $infos;
    }

    /// Hides the times, ports and paths.
    private function info(array $info): array
    {
        foreach ($info as $name => $value) {
            if (preg_match('/time|speed|port|socket|cainfo|capath|_id$/i', $name)) {
                $info[$name] = get_debug_type($value);
            }
        }

        return $info;
    }

    /// The value that a script writes as JSON.
    public function value(mixed $json): mixed
    {
        if (\is_string($json)) {
            return match ($json[0] ?? '') {
                '$' => $this->variables[substr($json, 1)],
                '#' => \constant(substr($json, 1)),
                '@' => "http://127.0.0.1:{$this->port}".substr($json, 1),
                default => $json,
            };
        }
        if (!\is_array($json)) {
            return $json;
        }
        if (array_is_list($json)) {
            return array_map($this->value(...), $json);
        }
        $value = reset($json);

        return match (key($json)) {
            'map' => array_combine(array_map(fn ($pair) => $this->value($pair[0]), $value), array_map(fn ($pair) => $this->value($pair[1]), $value)),
            'callback' => new Callback($value, $this),
            'object' => new stdClass(),
            'text' => new Text($value),
        };
    }

    /// A value as JSON.
    public function describe(mixed $value): mixed
    {
        if (\is_string($value)) {
            $text = $this->mask($value);

            return mb_check_encoding($text, 'UTF-8') ? $text : ['base64' => base64_encode($text)];
        }
        if (\is_float($value)) {
            return ['float' => (string) $value];
        }
        if (\is_object($value) || \is_resource($value)) {
            $name = array_search($value, $this->variables, true);

            return [get_debug_type($value) => false === $name ? null : $name];
        }
        if (\is_array($value) && !array_is_list($value)) {
            return ['map' => array_map(fn ($key, $item) => [$key, $this->describe($item)], array_keys($value), $value)];
        }

        return \is_array($value) ? array_map($this->describe(...), $value) : ($value === $this->port ? 'PORT' : $value);
    }

    private function thrown(Throwable $e): array
    {
        $thrown = [$e::class, $this->mask($e->getMessage())];

        return $e->getPrevious() ? [...$thrown, $this->thrown($e->getPrevious())] : $thrown;
    }

    private function mask(string $text): string
    {
        $text = str_replace((string) $this->port, 'PORT', $text);

        // Durations, and the port of this end
        return preg_replace('/\d+(?= (?:ms|milliseconds)\b)|(?<= port )\d+/', 'N', $text);
    }
}

$port = start_server();
$outcomes = $outputs = [];
foreach (json_decode(file_get_contents(__DIR__.'/php_curl_cases.json'), true, 512, \JSON_THROW_ON_ERROR) as $name => $steps) {
    $script = new Script($port);
    set_error_handler($script->error(...));
    ob_start();
    $outcomes[$name] = array_map($script->step(...), $steps);
    if ('' !== $output = ob_get_clean()) {
        $outputs[$name] = $output;
    }
    restore_error_handler();
    // The handles close their connections
    unset($script);
    gc_collect_cycles();
}
$document = ['cases' => $outcomes, 'stdout' => $outputs];
echo json_encode($document, \JSON_PRETTY_PRINT | \JSON_UNESCAPED_SLASHES | \JSON_UNESCAPED_UNICODE | \JSON_THROW_ON_ERROR), "\n";
