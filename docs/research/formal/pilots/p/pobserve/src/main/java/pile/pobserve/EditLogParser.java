package pile.pobserve;

import java.util.regex.Matcher;
import java.util.regex.Pattern;
import java.util.stream.Stream;

import EditLog.pobserve.PEvents;
import EditLog.pobserve.PTypes;
import pobserve.commons.PObserveEvent;
import pobserve.commons.Parser;
import pobserve.runtime.events.PEvent;

/**
 * Turns one edit-log line into a PObserve event. CheckLogs hands it "key TAB ordinal TAB line",
 * where key names the segment chain (document/writer) and ordinal is the line's place in it.
 *
 * A log line is "<crc32c 8 hex> <json>" (pile-core/src/log.rs:11). Only top-level fields are read
 * (k, s, h, obj, by, src); the edit's text (ops) is never looked at. A JSON string inside ops
 * escapes its quotes, so "h":" can only match the record's own field.
 */
public class EditLogParser implements Parser<PEvent<?>> {
    private static final Pattern K = Pattern.compile("\"k\":\"(\\w+)\"");
    private static final Pattern S = Pattern.compile("\"s\":(\\d+)");
    private static final Pattern H = Pattern.compile("\"h\":\"([0-9a-f]+)\"");
    private static final Pattern OBJ = Pattern.compile("\"obj\":\"b3:([0-9a-f]{16})");
    private static final Pattern BY = Pattern.compile("\"by\":\"(\\w+)\"");
    private static final Pattern SRC = Pattern.compile("\"src\":\"(\\w+)\"");

    @Override
    public Stream<PObserveEvent<PEvent<?>>> apply(Object obj) {
        String[] parts = ((String) obj).split("\t", 3);
        if (parts.length != 3 || parts[2].length() < 10 || parts[2].charAt(8) != ' ') {
            return Stream.empty();
        }
        String key = parts[0];
        long ordinal = Long.parseLong(parts[1]);
        String json = parts[2].substring(9);

        String k = first(K, json);
        if (k == null) {
            return Stream.empty();
        }
        PTypes.tRecKind kind;
        switch (k) {
            case "snap": kind = PTypes.tRecKind.SNAP; break;
            case "edit": kind = PTypes.tRecKind.EDIT; break;
            case "merge": kind = PTypes.tRecKind.MERGE; break;
            case "save": kind = PTypes.tRecKind.SAVE; break;
            case "open": kind = PTypes.tRecKind.OPEN; break;
            case "close": kind = PTypes.tRecKind.CLOSE; break;
            case "move": kind = PTypes.tRecKind.MOVE; break;
            default: return Stream.empty();
        }
        String s = first(S, json);
        // a snap names its object (b3:<blake3 hex>); the state hash is that hex's first 16 (log.rs:275)
        String h = kind == PTypes.tRecKind.SNAP ? first(OBJ, json) : last(H, json);
        PTypes.PTuple_kind_s_h_by_src_line record = new PTypes.PTuple_kind_s_h_by_src_line(
                kind, s == null ? -1 : Long.parseLong(s), orEmpty(h), orEmpty(first(BY, json)),
                orEmpty(first(SRC, json)), ordinal);
        PEvent<?> event = new PEvents.eRecord(record);
        // the ordinal is the timestamp: PObserve orders events by it, and the log's order is the truth
        return Stream.of(new PObserveEvent<>(key, ordinal, event, parts[2]));
    }

    private static String first(Pattern p, String s) {
        Matcher m = p.matcher(s);
        return m.find() ? m.group(1) : null;
    }

    private static String last(Pattern p, String s) {
        Matcher m = p.matcher(s);
        String out = null;
        while (m.find()) {
            out = m.group(1);
        }
        return out;
    }

    private static String orEmpty(String s) {
        return s == null ? "" : s;
    }
}
