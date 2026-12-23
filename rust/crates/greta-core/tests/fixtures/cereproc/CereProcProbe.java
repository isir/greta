import greta.auxiliary.tts.cereproc.CereProcTTS;
import greta.core.util.CharacterManager;
import greta.core.util.audio.Audio;
import greta.core.util.speech.Phoneme;
import greta.core.util.speech.Speech;
import greta.core.util.time.TimeMarker;
import greta.core.util.xml.XML;
import greta.core.util.xml.XMLParser;
import greta.core.util.xml.XMLTree;
import java.io.PrintStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.security.MessageDigest;
import java.util.List;

/**
 * Has Greta's own CereProcTTS speak every speech of FML files, on the library that Greta.ini of the current folder
 * names (record.sh puts the pretend engine there), and writes what becomes of each: what the engine heard, the
 * markers, the phonemes and the audio. Usage: CereProcProbe <calls.log of the voice> <out> <fml>...
 */
public class CereProcProbe {
    public static void main(String[] args) throws Exception {
        Path calls = Paths.get(args[0]);
        CereProcTTS tts = null;
        String broken = null;
        try {
            tts = new CereProcTTS(CharacterManager.getStaticInstance());
        } catch (RuntimeException e) {
            broken = e.toString();
        }
        try (PrintStream out = new PrintStream(Files.newOutputStream(Paths.get(args[1])), false, "UTF-8")) {
            for (String line : Files.readAllLines(calls, StandardCharsets.UTF_8)) {
                out.println("open\t" + line);
            }
            if (broken != null) {
                out.println("broken\t" + broken);
                args = new String[0];
            }
            for (int i = 2; i < args.length; i++) {
                XMLParser parser = XML.createParser();
                parser.setValidating(false);
                String fml = new String(Files.readAllBytes(Paths.get(args[i])), StandardCharsets.UTF_8);
                for (XMLTree child : parser.parseBuffer(fml).getChildrenElement()) {
                    if (child.isNamed("bml")) {
                        for (XMLTree node : child.getChildrenElement()) {
                            speak(tts, node, Paths.get(args[i]).getFileName().toString(), calls, out);
                        }
                    }
                }
            }
        }
        System.exit(0); // the senders for Furhat would go on trying to connect
    }

    private static void speak(CereProcTTS tts, XMLTree node, String file, Path calls, PrintStream out)
            throws Exception {
        Speech speech = new Speech((CharacterManager) null);
        speech.readFromXML(node, false);
        Files.write(calls, new byte[0]);
        tts.setSpeech(speech);
        tts.compute(true, true, true);
        out.println("speech\t" + file + "\t" + speech.getId());
        List<String> heard = Files.readAllLines(calls, StandardCharsets.UTF_8);
        for (String line : heard) {
            out.println("heard\t" + line);
        }
        out.print("marks");
        for (TimeMarker marker : speech.getTimeMarkers()) {
            out.print("\t" + marker.getName() + "=" + (marker.isConcretized() ? marker.getValue() : "none"));
        }
        out.print("\nphonemes");
        for (Phoneme phoneme : tts.getPhonemes()) {
            out.print("\t" + phoneme.getPhonemeType() + "=" + phoneme.getDuration());
        }
        Audio audio = tts.getAudio();
        if (audio == null) {
            out.println("\naudio\tnone");
            return;
        }
        StringBuilder sum = new StringBuilder();
        for (byte b : MessageDigest.getInstance("SHA-256").digest(audio.getBuffer())) {
            sum.append(String.format("%02x", b));
        }
        out.println("\naudio\t" + audio.getFormat() + "\t" + audio.getBuffer().length + "\t" + audio.getDuration()
                + "\t" + sum);
    }
}
