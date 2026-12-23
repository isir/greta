import greta.core.util.CharacterManager;
import greta.core.util.speech.Speech;
import greta.core.util.xml.XML;
import greta.core.util.xml.XMLParser;
import greta.core.util.xml.XMLTree;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Paths;

/**
 * Writes the SSML that AzureTTS sends to its worker for each speech of an FML file, one after the other, with Greta's
 * own classes: Speech.readFromXML, Speech.toSSML(0.0, 0.0, true, "#!", "!#"), then AzureTTS.java:285-287 (brackets
 * back, XML declaration removed). Usage (see record.sh): SsmlProbe <fml> <out>.
 */
public class SsmlProbe {
    public static void main(String[] args) throws Exception {
        String fml = new String(Files.readAllBytes(Paths.get(args[0])), StandardCharsets.UTF_8);
        XMLParser parser = XML.createParser();
        parser.setValidating(false);
        StringBuilder all = new StringBuilder();
        for (XMLTree child : parser.parseBuffer(fml).getChildrenElement()) {
            if (!child.isNamed("bml")) {
                continue;
            }
            for (XMLTree speechNode : child.getChildrenElement()) {
                Speech speech = new Speech((CharacterManager) null);
                speech.readFromXML(speechNode, false);
                String ssml = speech.toSSML(0.0, 0.0, true, "#!", "!#").toString(false);
                ssml = ssml.replace("#!", "<").replace("!#", ">");
                all.append(ssml.replace("<?xml version=\"1.0\" encoding=\"UTF-8\"?>", ""));
            }
        }
        if (all.length() == 0) {
            throw new IllegalArgumentException("no speech in " + args[0]);
        }
        Files.write(Paths.get(args[1]), all.toString().getBytes(StandardCharsets.UTF_8));
    }
}
