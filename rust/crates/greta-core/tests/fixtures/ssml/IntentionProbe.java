import greta.core.intentions.FMLTranslator;
import greta.core.intentions.Intention;
import greta.core.util.CharacterManager;
import greta.core.util.time.SynchPoint;
import greta.core.util.time.TimeMarker;
import greta.core.util.xml.XML;
import greta.core.util.xml.XMLParser;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Paths;

/**
 * Writes the intentions that FMLTranslator.FMLToIntentions makes of an FML file, one per line: id, name, type,
 * importance, then the first reference of its start and of its end (target and offset, or `-`).
 * Usage (see record.sh): IntentionProbe <fml> <out>.
 */
public class IntentionProbe {
    public static void main(String[] args) throws Exception {
        String fml = new String(Files.readAllBytes(Paths.get(args[0])), StandardCharsets.UTF_8);
        XMLParser parser = XML.createParser();
        parser.setValidating(false);
        StringBuilder all = new StringBuilder("id\tname\ttype\timportance\tstart\tend\n");
        for (Intention i : FMLTranslator.FMLToIntentions(parser.parseBuffer(fml), (CharacterManager) null)) {
            all.append(i.getId()).append('\t').append(i.getName()).append('\t').append(i.getType()).append('\t')
                    .append(i.getImportance()).append('\t').append(first(i.getStart())).append('\t')
                    .append(first(i.getEnd())).append('\n');
        }
        Files.write(Paths.get(args[1]), all.toString().getBytes(StandardCharsets.UTF_8));
    }

    private static String first(TimeMarker marker) {
        if (marker.getReferences().isEmpty()) {
            return "-";
        }
        SynchPoint reference = marker.getReferences().get(0);
        return reference.getTargetName() + " " + reference.getOffset();
    }
}
