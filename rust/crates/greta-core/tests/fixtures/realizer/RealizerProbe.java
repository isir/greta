import greta.core.animation.mpeg4.MPEG4Animatable;
import greta.core.behaviorrealizer.Realizer;
import greta.core.keyframes.AudioKeyFrame;
import greta.core.keyframes.Keyframe;
import greta.core.keyframes.KeyframePerformer;
import greta.core.keyframes.PhonemSequence;
import greta.core.signals.BMLTranslator;
import greta.core.signals.Signal;
import greta.core.util.CharacterManager;
import greta.core.util.Mode;
import greta.core.util.environment.Environment;
import greta.core.util.id.ID;
import greta.core.util.id.IDProvider;
import greta.core.util.time.TimeMarker;
import greta.core.util.xml.XML;
import greta.core.util.xml.XMLParser;
import greta.core.util.xml.XMLTree;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;

/**
 * Runs Greta's own Behavior Realizer on recorded BML, as the loopback config's BML Receiver does (BMLReceiver.java:
 * BMLTranslator.BMLToSignals, then performSignals), with the Environment, Character Manager and MPEG4 Animatable of
 * that config, and writes what it computed: lastKeyFrameTime − absoluteStartTime, every signal's time markers after
 * the realizer's temporizer, every keyframe's offset from absoluteStartTime. No TTS: a speech gets no audio here.
 * Usage (see record.py): RealizerProbe <bml> <out.tsv> [<bml> <out.tsv>…], from bin/.
 */
public class RealizerProbe {
    /** Captures absoluteStartTime and lastKeyFrameTime instead of registering the callbacks. */
    static class Probe extends Realizer {
        double start = Double.NaN;
        double end = Double.NaN;

        Probe(CharacterManager cm) {
            super(cm);
        }

        @Override
        public synchronized void addAnimation(ID id, double absoluteStartTime, double lastKeyFrameTime) {
            start = absoluteStartTime;
            end = lastKeyFrameTime;
        }
    }

    public static void main(String[] args) throws Exception {
        Environment environment = new Environment();
        CharacterManager cm = new CharacterManager(environment);
        environment.addNode(new MPEG4Animatable(cm));
        for (int i = 0; i + 1 < args.length; i += 2) {
            String text = new String(Files.readAllBytes(Paths.get(args[i])), StandardCharsets.UTF_8);
            XMLParser parser = XML.createParser();
            parser.setValidating(false);
            XMLTree bml = parser.parseBuffer(text);
            Mode mode = BMLTranslator.getDefaultBMLMode();
            if (bml.hasAttribute("composition")) {
                mode.setCompositionType(bml.getAttribute("composition"));
            }
            List<Signal> signals = BMLTranslator.BMLToSignals(bml, cm);
            Probe realizer = new Probe(cm);
            final List<Keyframe> keyframes = new ArrayList<>();
            realizer.addKeyframePerformer(new KeyframePerformer() {
                public void performKeyframes(List<Keyframe> k, ID id) {
                    keyframes.addAll(k);
                }

                public void performKeyframes(List<Keyframe> k, ID id, Mode m) {
                    keyframes.addAll(k);
                }
            });
            realizer.performSignals(signals, IDProvider.createID("probe"), mode);
            StringBuilder out = new StringBuilder();
            out.append(String.format(Locale.ROOT, "last\t%.9f%n", realizer.end - realizer.start));
            for (Signal s : signals) {
                StringBuilder markers = new StringBuilder();
                for (TimeMarker tm : s.getTimeMarkers()) {
                    if (tm.isConcretized()) {
                        markers.append(String.format(Locale.ROOT, "%s%s=%.9f", markers.length() == 0 ? "" : ",",
                                tm.getName(), tm.getValue()));
                    }
                }
                out.append(String.format(Locale.ROOT, "signal\t%s\t%s\t%s%n", s.getClass().getSimpleName(), s.getId(),
                        markers));
            }
            for (Keyframe k : keyframes) {
                double extra = Double.NaN;
                if (k instanceof AudioKeyFrame) {
                    extra = ((AudioKeyFrame) k).getDuration();
                }
                if (k instanceof PhonemSequence) {
                    extra = ((PhonemSequence) k).getDuration();
                }
                String phase;
                try {
                    phase = k.getPhaseType();
                } catch (UnsupportedOperationException e) { // SpeechKeyframe, among others
                    phase = "";
                }
                out.append(String.format(Locale.ROOT, "keyframe\t%s\t%s\t%s\t%s\t%.9f\t%.9f%n",
                        k.getClass().getSimpleName(), k.getModality(), k.getId(), phase,
                        k.getOffset() - realizer.start, extra));
            }
            Files.write(Paths.get(args[i + 1]), out.toString().getBytes(StandardCharsets.UTF_8));
        }
        System.exit(0); // the Realizer's callback thread would keep the JVM alive
    }
}
