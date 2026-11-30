<?php
// A distinct exception thrown while another unwinds through finally.
$cases = [];
foreach ([false, true] as $hasPrevious) {
    $original = new RuntimeException('original', 17);
    $existing = $hasPrevious ? new LogicException('existing', 23) : null;
    $rollback = new Exception('rollback', 31, $existing);
    try {
        try { throw $original; } finally { throw $rollback; }
    } catch (Throwable $error) {
        $chain = [];
        do {
            $chain[] = [get_class($error), $error->getMessage(), $error->getCode()];
            $error = $error->getPrevious();
        } while ($error !== null);
        $cases[] = [$hasPrevious, $chain];
    }
}
echo json_encode($cases, JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES), "\n";
