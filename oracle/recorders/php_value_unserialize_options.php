<?php
// unserialize() with its options and the settings that change it, for
// crates/php2rs-compatibility-tools/tests/value/data/unserialize_options.json
// (scripts/record.sh value-unserialize-options): allowed_classes (true or
// a list), max_depth, unserialize_callback_func, an autoloader that throws,
// typed properties and __wakeup() that throw. For each case: the input (in
// base64), the settings, what came back (described, or false), the
// warnings in the order the error handler got them, the exception thrown,
// and the classes asked of the autoloader and of the callback.

ini_set('display_errors', 'stderr');

enum Suit
{
    case Hearts;
}

final class Known
{
    public $a = 'default a';
    public $b = 'default b';
}

final class Typed
{
    public string $s = '';
    public ?Known $known = null;
}

final class Wakes
{
    public $ok = false;

    public function __wakeup(): void
    {
        if (!$this->ok) {
            throw new BadMethodCallException('Cannot unserialize '.self::class);
        }
    }
}

final class Callback
{
    public static array $calls = [];

    public static function throws(string $class): never
    {
        self::$calls[] = $class;

        throw new InvalidArgumentException(sprintf('Message class "%s" not found during decoding.', $class));
    }

    public static function nothing(string $class): void
    {
        self::$calls[] = $class;
    }
}

$autoloaded = [];
$autoloadThrows = false;
spl_autoload_register(static function (string $class) use (&$autoloaded, &$autoloadThrows) {
    $autoloaded[] = $class;
    if ($autoloadThrows) {
        throw new LogicException('Autoloading is not allowed.');
    }
});

function describe(mixed $value): mixed
{
    return match (true) {
        null === $value => ['null'],
        is_bool($value) => ['bool', $value],
        is_int($value) => ['int', $value],
        is_float($value) => ['float', is_finite($value) ? $value : (string) $value],
        is_string($value) => ['string', base64_encode($value)],
        is_array($value) => ['array', array_map(null, array_map('strval', array_keys($value)), array_map('describe', array_values($value)))],
        $value instanceof UnitEnum => ['enum', $value::class, $value->name],
        default => ['object', get_class($value), array_map(null, array_map(static fn ($k) => base64_encode((string) $k), array_keys((array) $value)), array_map('describe', array_values((array) $value)))],
    };
}

// A deeply nested value as its depth (arrays and objects counted), so that
// the recording stays small.
function depth(mixed $value): int
{
    $depth = 0;
    while (is_array($value) || is_object($value)) {
        ++$depth;
        $members = (array) $value;
        $value = reset($members);
    }

    return $depth;
}

function nest(string $open, string $close, int $depth, string $inner): string
{
    return str_repeat($open, $depth).$inner.str_repeat($close, $depth);
}

$cases = [];
$case = static function (string $name, string $data, array $settings = []) use (&$cases) {
    $cases[$name] = [$data, $settings];
};

// Classes that are not defined, with allowed_classes true or a list.
$case('unknown_class', 'O:7:"Missing":1:{s:1:"a";i:1;}');
$case('unknown_class_callback_throws', 'a:2:{i:0;i:1;i:1;O:7:"Missing":0:{}}', ['callback' => 'Callback::throws']);
$case('unknown_class_callback_defines_nothing', 'O:7:"Missing":1:{s:1:"a";i:1;}', ['callback' => 'Callback::nothing']);
$case('unknown_class_not_allowed_callback', 'O:7:"Missing":0:{}', ['allowed' => ['Known'], 'callback' => 'Callback::throws']);
$case('known_class_not_allowed', 'O:5:"Known":1:{s:1:"a";i:1;}', ['allowed' => ['Missing']]);
$case('known_class_allowed', 'O:5:"Known":1:{s:1:"a";i:1;}', ['allowed' => ['known'], 'callback' => 'Callback::throws']);
$case('unknown_class_autoload_throws', 'O:7:"Missing":0:{}', ['autoload_throws' => true, 'callback' => 'Callback::throws']);
$case('unknown_class_twice', 'a:2:{i:0;O:7:"Missing":0:{}i:1;O:7:"Missing":0:{}}', ['callback' => 'Callback::nothing']);

// Serializable payloads (C:).
$case('serializable_unknown', 'a:2:{i:0;C:7:"Missing":3:{abc}i:1;i:2;}');
$case('serializable_unknown_not_allowed', 'C:7:"Missing":3:{abc}', ['allowed' => []]);
$case('serializable_unknown_callback_throws', 'C:7:"Missing":3:{abc}', ['callback' => 'Callback::throws']);
$case('serializable_known_not_serializable', 'C:5:"Known":3:{abc}');

$case('incomplete_class_name_in_payload', 'O:6:"Signed":2:{s:27:"__PHP_Incomplete_Class_Name";s:8:"stdClass";s:1:"a";i:1;}', ['allowed' => []]);
$case('serializable_unknown_callback_defines_nothing', 'C:7:"Missing":x:{}', ['callback' => 'Callback::nothing']);
$case('enum_unknown_class_with_callback', 'E:6:"Nope:A";', ['callback' => 'Callback::throws']);
$case('std_class_not_allowed', 'O:8:"stdClass":1:{s:1:"a";i:1;}', ['allowed' => []]);

// A reference to an object while its properties are read.
$case('reference_to_the_object_being_read', 'O:8:"stdClass":2:{s:1:"a";i:1;s:4:"self";r:1;}', ['self' => 'self']);
$case('reference_to_the_outer_object', 'O:5:"Known":1:{s:1:"a";a:1:{i:0;R:1;}}', ['self' => 'a']);

// Typed properties and __wakeup().
$case('typed_property_mismatch', 'O:5:"Typed":1:{s:1:"s";b:1;}');
$case('typed_property_object_mismatch', 'O:5:"Typed":1:{s:5:"known";O:7:"Missing":0:{}}');
$case('typed_property_ok', 'O:5:"Typed":2:{s:1:"s";s:1:"x";s:5:"known";O:5:"Known":0:{}}');
$case('wakeup_throws', 'a:1:{i:0;O:5:"Wakes":0:{}}');
$case('wakeup_ok', 'O:5:"Wakes":1:{s:2:"ok";b:1;}');

// Enum cases.
$case('enum_known', 'E:11:"Suit:Hearts";');
$case('enum_unknown_case', 'E:11:"Suit:Spades";');
$case('enum_unknown_class', 'a:1:{i:0;E:6:"Nope:A";}');
$case('enum_unknown_class_autoload_throws', 'E:6:"Nope:A";', ['autoload_throws' => true, 'callback' => 'Callback::throws']);
$case('enum_not_an_enum', 'E:7:"Known:a";');

// Depth: arrays and objects count, the top level is depth 1.
foreach ([4095, 4096, 4097] as $depth) {
    $case("arrays_$depth", nest('a:1:{i:0;', '}', $depth, 'i:1;'), ['deep' => true, 'nest' => ['a:1:{i:0;', '}', $depth, 'i:1;']]);
    $case("objects_$depth", nest('O:8:"stdClass":1:{s:1:"a";', '}', $depth, 'i:1;'), ['deep' => true, 'nest' => ['O:8:"stdClass":1:{s:1:"a";', '}', $depth, 'i:1;']]);
}
$case('mixed_4097', nest('a:1:{i:0;O:8:"stdClass":1:{s:1:"a";', '}}', 2048, 'a:1:{i:0;i:1;}'), ['deep' => true, 'nest' => ['a:1:{i:0;O:8:"stdClass":1:{s:1:"a";', '}}', 2048, 'a:1:{i:0;i:1;}']]);
$case('max_depth_2_ok', 'a:1:{i:0;a:1:{i:0;i:1;}}', ['max_depth' => 2]);
$case('max_depth_2_exceeded', 'a:1:{i:0;a:1:{i:0;a:0:{}}}', ['max_depth' => 2]);
$case('max_depth_2_nonempty_exceeded', 'a:1:{i:0;a:1:{i:0;a:1:{i:0;i:1;}}}', ['max_depth' => 2]);
$case('max_depth_1_empty_object_inside', 'a:1:{i:0;O:8:"stdClass":0:{}}', ['max_depth' => 1]);
$case('max_depth_1_object_inside', 'a:1:{i:0;O:8:"stdClass":1:{s:1:"a";i:1;}}', ['max_depth' => 1]);
$case('max_depth_1_object_at_top', 'O:8:"stdClass":1:{s:1:"a";i:1;}', ['max_depth' => 1]);
$case('max_depth_1_second_element', 'a:2:{i:0;i:1;i:1;a:1:{i:0;i:1;}}', ['max_depth' => 1]);
$case('max_depth_2_siblings', 'a:2:{i:0;a:1:{i:0;i:1;}i:1;a:1:{i:0;i:1;}}', ['max_depth' => 2]);
$case('max_depth_1_incomplete_inside', 'a:1:{i:0;O:7:"Missing":1:{s:1:"a";i:1;}}', ['max_depth' => 1]);
$case('max_depth_0_unlimited', nest('a:1:{i:0;', '}', 5000, 'i:1;'), ['max_depth' => 0, 'deep' => true, 'nest' => ['a:1:{i:0;', '}', 5000, 'i:1;']]);

// Malformed data: the offset of each error.
foreach ([
    'not_serialized' => '{"message": "bar"}',
    'empty' => '',
    'one_letter' => 'x',
    'int_without_semicolon' => 'i:12',
    'string_too_short' => 'a:1:{i:0;s:3:"ab";}',
    'array_count_too_high' => 'a:2:{i:0;i:1;}',
    'bad_value_in_object' => 'O:8:"stdClass":1:{s:1:"a";X;}',
    'bad_value_deep' => 'a:1:{i:0;a:1:{i:0;a:1:{i:0;Q;}}}',
    'bad_key' => 'a:1:{b:1;i:1;}',
    'missing_close' => 'a:1:{i:0;i:1;',
    'reference_to_nothing' => 'a:1:{i:0;r:5;}',
    'extra_data' => 'a:1:{i:0;i:1;}garbage',
    'extra_data_after_int' => 'i:5;i:6;',
    'string_length_overrun' => 's:10:"ab";',
    'string_missing_semicolon' => 's:2:"ab"',
    'string_missing_semicolon_in_array' => 'a:1:{i:0;s:2:"ab"}',
    'array_bad_close' => 'a:1:{i:0;i:1;]',
    'array_negative_count' => 'a:-1:{}',
    'array_bad_open' => 'a:1:[i:0;i:1;}',
    'array_missing_value' => 'a:1:{s:1:"a";}',
    'array_empty_body' => 'a:1:{}',
    'object_bad_close' => 'O:8:"stdClass":1:{s:1:"a";i:1;]',
    'object_count_too_high' => 'O:8:"stdClass":2:{s:1:"a";i:1;}',
    'object_class_length_wrong' => 'O:9:"stdClass":0:{}',
    'object_class_name_invalid' => 'O:8:"std;lass":0:{}',
    'object_int_key' => 'O:8:"stdClass":1:{i:0;i:1;}',
    'object_bad_value_in_incomplete' => 'O:7:"Missing":1:{s:1:"a";X;}',
    'bool_two' => 'b:2;',
    'float_trailing_letter' => 'd:1.5x;',
    'null_without_semicolon' => 'N',
    'int_no_digits' => 'i:;',
    'float_key' => 'a:1:{d:1.5;i:1;}',
    'null_key' => 'a:1:{N;i:1;}',
    'reference_at_top' => 'r:1;',
    'reference_to_array' => 'a:2:{i:0;a:0:{}i:1;r:2;}',
    'reference_after_value' => 'a:2:{i:0;i:7;i:1;R:2;}',
    'serializable_short_payload' => 'C:7:"Missing":3:{ab}',
    'serializable_bad_close' => 'C:7:"Missing":3:{abc]',
    'enum_without_case' => 'E:4:"Nope";',
    'enum_empty_case' => 'E:5:"Suit:";',
    'escaped_string' => 'S:3:"\\61bc";',
    'escaped_string_bad_hex' => 'S:3:"\\6xbc";',
    'array_count_above_half_the_rest' => 'a:2:{}}}',
    'array_count_half_the_rest' => 'a:2:{}}}}',
    'array_empty_body_nested' => 'a:1:{i:0;a:1:{}}',
    'object_empty_body' => 'O:8:"stdClass":1:{}',
    'string_no_room_for_quote' => 's:3:"abc',
    'string_too_long_for_rest' => 's:3:"ab',
    'string_no_semicolon_at_end' => 's:3:"abc"',
    'object_class_length_overrun' => 'O:50:"stdClass":0:{}',
    'object_no_colon_after_class' => 'O:8:"stdClass"x0:{}',
    'object_bad_count' => 'O:8:"stdClass":x:{}',
    'object_bad_open' => 'O:8:"stdClass":0:x}',
    'object_bad_key' => 'O:8:"stdClass":0:{x',
    'enum_name_overrun' => 'E:20:"Nope:A";',
    'enum_name_length_wrong' => 'E:6:"Suit:";',
    'serializable_class_overrun' => 'C:50:"Missing":0:{}',
    'serializable_payload_too_long' => 'C:7:"Missing":5:{ab}',
    'serializable_empty_payload' => 'C:7:"Missing":0:{}',
    'int_out_of_range' => 'i:99999999999999999999;',
    'int_key_out_of_range' => 'a:1:{i:-99999999999999999999;i:1;}',
    'int_plus' => 'i:+5;',
    'float_forms' => 'a:5:{i:0;d:.5;i:1;d:5.;i:2;d:1e5;i:3;d:-INF;i:4;d:+1.5;}',
    'bool_leading_zero' => 'b:01;',
    'lengths_with_leading_zeros' => 'a:01:{i:0;O:08:"stdClass":01:{s:01:"a";i:1;}}',
    'null_extra_data' => 'N;x',
    'escaped_key' => 'a:1:{S:1:"\\61";i:1;}',
    'bad_value_after_object' => 'a:2:{i:0;O:8:"stdClass":0:{}i:1;X;}',
] as $name => $data) {
    $case($name, $data);
}

$out = [];
foreach ($cases as $name => [$data, $settings]) {
    Callback::$calls = [];
    $autoloaded = [];
    $autoloadThrows = $settings['autoload_throws'] ?? false;
    ini_set('unserialize_callback_func', $settings['callback'] ?? '');
    $options = ['allowed_classes' => $settings['allowed'] ?? true];
    if (isset($settings['max_depth'])) {
        $options['max_depth'] = $settings['max_depth'];
    }
    $warnings = [];
    set_error_handler(static function (int $level, string $message) use (&$warnings) {
        $warnings[] = [$level, $message];

        return true;
    });
    $exception = null;
    $result = null;
    try {
        $value = unserialize($data, $options);
        if (isset($settings['self'])) {
            // the object itself, found again in one of its properties
            $inner = $value->{$settings['self']};
            $inner = is_array($inner) ? reset($inner) : $inner;
            $result = ['self', get_class($value), $inner === $value];
        } else {
            $result = ($settings['deep'] ?? false) && false !== $value ? ['depth', depth($value)] : describe($value);
        }
    } catch (Throwable $e) {
        $exception = [get_class($e), $e->getMessage()];
    } finally {
        restore_error_handler();
    }
    $out[] = [
        'name' => $name,
        // a deeply nested input is recorded as how to build it: the opening
        // and closing texts, how many times, and what is inside
        'data' => isset($settings['nest']) ? null : base64_encode($data),
        'nest' => $settings['nest'] ?? null,
        'allowed' => $settings['allowed'] ?? true,
        'max_depth' => $settings['max_depth'] ?? null,
        'callback' => $settings['callback'] ?? null,
        'autoload_throws' => $autoloadThrows,
        'self' => $settings['self'] ?? null,
        'result' => $result,
        'warnings' => $warnings,
        'exception' => $exception,
        'autoloaded' => $autoloaded,
        'callback_calls' => Callback::$calls,
    ];
}

echo json_encode(['php' => PHP_VERSION, 'cases' => $out], JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_PRESERVE_ZERO_FRACTION), "\n";
