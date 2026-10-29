package pile.pobserve;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;
import java.util.function.Supplier;
import java.util.stream.Stream;

import EditLog.pobserve.PMachines;
import pobserve.junit.PObserveLogAppender;
import pobserve.junit.TotalEventSequencer;

/**
 * Reads every segment under a pile log folder (.pile/log), read-only, and checks each segment
 * chain (the folder holding a writer's day segments) against the EditLogRules spec with
 * PObserve's in-process appender. Prints one line per chain that breaks a rule, then a summary.
 *
 * Usage: CheckLogs <.pile/log folder>
 */
public final class CheckLogs {
    public static void main(String[] args) throws IOException {
        Path root = Path.of(args[0]);
        Map<String, List<Path>> chains = new TreeMap<>();
        try (Stream<Path> files = Files.walk(root)) {
            files.filter(p -> p.toString().endsWith(".log") && Files.isRegularFile(p)).forEach(p ->
                    chains.computeIfAbsent(root.relativize(p.getParent()).toString(), k -> new ArrayList<>()).add(p));
        }
        long start = System.nanoTime();
        int failed = 0;
        long lines = 0;
        for (Map.Entry<String, List<Path>> chain : chains.entrySet()) {
            List<Supplier<?>> specs = List.of(new PMachines.EditLogRules.Supplier());
            PObserveLogAppender appender = new PObserveLogAppender(new EditLogParser(), new TotalEventSequencer(specs));
            List<Path> segments = chain.getValue();
            segments.sort(null);                               // day segments: YYYY-MM-DD.log
            long ordinal = 0;
            for (Path segment : segments) {
                for (String line : Files.readAllLines(segment, StandardCharsets.UTF_8)) {
                    appender.append(chain.getKey() + "\t" + ordinal++ + "\t" + line);
                }
            }
            lines += ordinal;
            try {
                appender.close();
            } catch (RuntimeException e) {
                failed++;
                String message = String.valueOf(e.getMessage());
                int cut = message.indexOf("Event replay");
                System.out.println("FAIL " + chain.getKey() + ": "
                        + (cut > 0 ? message.substring(0, cut) : message).replace('\n', ' ').trim());
            }
        }
        System.out.printf("%d chains, %d lines, %d broke a rule, %.1f s%n",
                chains.size(), lines, failed, (System.nanoTime() - start) / 1e9);
    }
}
