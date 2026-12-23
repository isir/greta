import greta.auxiliary.Microsaccade.MicrosaccadeFrame;
import greta.auxiliary.modiff_vq.MODIFF_VQFrame;
import greta.auxiliary.openface2.util.OpenFaceFrame;
import greta.core.animation.mpeg4.fap.FAPFrame;
import greta.core.animation.mpeg4.fap.FAPFramePerformer;
import greta.core.animation.mpeg4.fap.FAPType;
import greta.core.animation.mpeg4.fap.filters.FaceBlender;
import greta.core.animation.mpeg4.fap.filters.LipBlender;
import greta.core.behaviorplanner.Planner;
import greta.core.behaviorrealizer.Realizer;
import greta.core.intentions.FMLTranslator;
import greta.core.intentions.Intention;
import greta.core.keyframes.Keyframe;
import greta.core.keyframes.KeyframePerformer;
import greta.core.keyframes.face.AUAPFrameInterpolator;
import greta.core.keyframes.face.AUKeyFrame;
import greta.core.keyframes.face.FaceKeyframePerformer;
import greta.core.keyframes.face.SimpleAUPerformer;
import greta.core.repositories.AUAPFrame;
import greta.core.signals.BMLTranslator;
import greta.core.signals.GazeSignal;
import greta.core.signals.HeadSignal;
import greta.core.signals.Signal;
import greta.core.signals.SignalPerformer;
import greta.core.signals.SpeechSignal;
import greta.core.util.CharacterManager;
import greta.core.util.IniManager;
import greta.core.util.Mode;
import greta.core.util.audio.Audio;
import greta.core.util.environment.Environment;
import greta.core.util.id.ID;
import greta.core.util.id.IDProvider;
import greta.core.util.speech.Phoneme;
import greta.core.util.speech.Speech;
import greta.core.util.speech.TTS;
import greta.core.util.time.TimeMarker;
import greta.core.util.time.Timer;
import greta.core.util.xml.XML;
import greta.core.util.xml.XMLTree;
import java.io.BufferedReader;
import java.io.InputStreamReader;
import java.lang.reflect.Method;
import java.net.InetAddress;
import java.net.ServerSocket;
import java.net.Socket;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import java.util.Random;
import java.util.concurrent.CountDownLatch;
import javax.sound.sampled.AudioFormat;
import javax.swing.JCheckBox;

/**
 * Records what Greta's own classes do for the ways in of the MODIFF_VQ configuration, with the clock, the environment
 * and the sessions of BodyProbe, or those of FaceProbe. Started by record.py, from bin/; the formats are in record.py.
 *
 *   WaysProbe session LIST OUT EVERY   as BodyProbe session, but each file is an FML document, played as the turn
 *                                      manager does (TurnManagementModel.load): Planner → Realizer → body
 *   WaysProbe documents LIST OUT       the speeches that the planner hands on for each file of LIST, played so, and the
 *                                      heads, but for those that it draws itself
 *   WaysProbe modiff LINES OUT         the faces that the module of MODIFF_VQ makes of each line of a model
 *   WaysProbe blend OUT                pairs of faces, and what the Face Blender makes of them
 *   WaysProbe openface MESSAGES OUT    the lines that a model gets for the messages of OpenFace
 *   WaysProbe chain LINES LIST OUT     as FaceProbe stream, with a model's lines (frame, tab, line) in the Face Blender
 *   WaysProbe saccades OUT             the movements of the module Microsaccade in every direction, each by every angle,
 *                                      blended into one timeline
 */
public class WaysProbe {

    /**
     * Everything between two markers takes a second, spaces no time; each sound is silence. The phonemes are those that
     * AzureTTS gives a speech without any (AzureTTS.java:410-418), an empty one included.
     */
    static class Voice implements TTS {
        Speech speech;
        double end;

        public void setSpeech(Speech speech) {
            this.speech = speech;
        }

        public void compute(boolean times, boolean audio, boolean phonemes) {
            end = 0;
            for (Object element : speech.getSpeechElements()) {
                if (element instanceof TimeMarker) {
                    ((TimeMarker) element).setValue(speech.getStart().getValue() + end);
                } else if (!(element instanceof String) || !((String) element).trim().isEmpty()) {
                    end += 1;
                }
            }
        }

        public List<Phoneme> getPhonemes() {
            List<Phoneme> pauses = new ArrayList<Phoneme>();
            for (int i = 0; i < 3; i++) {
                pauses.add(new Phoneme(Phoneme.PhonemeType.pause, 0.1f));
            }
            return pauses;
        }

        public Audio getAudio() {
            return new Audio(new AudioFormat(16000f, 16, 1, true, false), new byte[(int) (end * 32000)]);
        }

        public boolean isInterruptionReactionSupported() {
            return false;
        }
    }

    /** TurnManagementModel.load, but for the files it writes; with HALT, its triggerHaltInterruption. */
    static class Load implements BodyProbe.Way {
        Planner planner;

        public void play(String what, Realizer realizer, CharacterManager cm, ID id, Mode mode) throws Exception {
            if (planner == null) {
                planner = new Planner(cm);
                planner.addSignalPerformer(realizer);
            }
            List<Intention> intentions = FMLTranslator.FMLToIntentions(parse(read(what)), cm);
            Mode own = FMLTranslator.getDefaultFMLMode();
            own.setCompositionType(mode.getCompositionType());
            own.setReactionType(mode.getReactionType());
            if (mode.getCompositionType().name().equals("replace")) {
                own.setReactionDuration("SHORT");
                own.setSocialAttitude("neutral");
                planner.performIntentions(intentions, id, own);
            } else {
                planner.performIntentions(intentions, id, own, BMLTranslator.BMLToSignals(parse(copy(what)), cm));
            }
        }
    }

    static XMLTree parse(String text) throws Exception {
        greta.core.util.xml.XMLParser parser = XML.createParser();
        parser.setValidating(false);
        return parser.parseBuffer(text);
    }

    static String read(String file) throws Exception {
        return new String(Files.readAllBytes(Paths.get(file)), StandardCharsets.ISO_8859_1);
    }

    /** What TurnManagementModel.FMLToBML writes: the lines of the BML part. */
    static String copy(String file) throws Exception {
        StringBuilder kept = new StringBuilder();
        for (String line : read(file).split("\r?\n")) {
            boolean left = false;
            for (String word : new String[] {"fml", "<?xml", "<rest", "<certainty", "<emotion", "<performative",
                "<iconic", "<deictic", "<beat"}) {
                left |= line.contains(word);
            }
            if (!left) {
                kept.append(line).append('\n');
                if (line.contains("<speech")) {
                    kept.append("<description level=\"1\" type=\"gretabml\"><reference>tmp/from-fml-apml.pho"
                            + "</reference></description>\n");
                }
            }
        }
        return kept.toString();
    }

    static void documents(String list, String out, CharacterManager cm) throws Exception {
        Planner planner = new Planner(cm);
        final List<String> lines = new ArrayList<String>();
        final String[] current = new String[1];
        final List<Signal> bml = new ArrayList<Signal>();
        planner.addSignalPerformer(new SignalPerformer() {
            public void performSignals(List<Signal> signals, ID id, Mode mode) {
                for (Signal signal : signals) {
                    String line = current[0] + "\t" + signal.getModality() + "\t" + signal.getId();
                    if (signal instanceof HeadSignal && bml.contains(signal)) {
                        lines.add(line + "\t" + ((HeadSignal) signal).getLexeme() + "\t"
                                + time(signal.getStart()) + "\t" + time(signal.getEnd()));
                    } else if (signal instanceof SpeechSignal) {
                        lines.add(line);
                    }
                }
            }
        });
        for (String file : Files.readAllLines(Paths.get(list), StandardCharsets.UTF_8)) {
            current[0] = file;
            bml.clear();
            bml.addAll(BMLTranslator.BMLToSignals(parse(copy(file)), cm));
            planner.performIntentions(FMLTranslator.FMLToIntentions(parse(read(file)), cm),
                    IDProvider.createID("probe"), FMLTranslator.getDefaultFMLMode(), new ArrayList<Signal>(bml));
        }
        BodyProbe.write(out, lines);
    }

    /** The module of MODIFF_VQ with every box ticked, as if a model had connected: "Enable" would open the port. */
    static MODIFF_VQFrame module(FAPFramePerformer faces) throws Exception {
        MODIFF_VQFrame module = new MODIFF_VQFrame(FaceProbe.cm);
        FaceProbe.field(MODIFF_VQFrame.class, "parent").set(module, new FaceProbe.Probe(FaceProbe.cm));
        for (String box : new String[] {"perform", "selectAllAus_checkbox"}) {
            ((JCheckBox) FaceProbe.field(MODIFF_VQFrame.class, box).get(module)).doClick();
        }
        SimpleAUPerformer performer = new SimpleAUPerformer(FaceProbe.cm);
        performer.addFAPFramePerformer(faces);
        module.addAUPerformer(performer);
        return module;
    }

    /** One line per frame. */
    static void modiff(List<String> lines) throws Exception {
        final FaceProbe.Frames frames = new FaceProbe.Frames();
        MODIFF_VQFrame module = module(new FAPFramePerformer() {
            public void performFAPFrames(List<FAPFrame> all, ID id) {
                for (FAPFrame frame : all) {
                    frames.add(frame);
                }
            }

            public void performFAPFrame(FAPFrame frame, ID id) {
                frames.add(frame);
            }
        });
        int frame = (int) (FaceProbe.clock.now * 25);
        for (String line : lines) {
            FaceProbe.clock.now = frame++ * 0.04 + FaceProbe.INTO_FRAME;
            module.loadMODIFF_VQ(line);
        }
    }

    static final int PAIRS = 200;

    static List<String> blend() throws Exception {
        FaceBlender blender = new FaceBlender(FaceProbe.cm);
        Method blend = FaceBlender.class.getDeclaredMethod("blend", FAPFrame.class, FAPFrame.class);
        blend.setAccessible(true);
        Random random = new Random(20261223);
        List<String> lines = new ArrayList<String>();
        for (int i = 0; i < PAIRS; i++) {
            FAPFrame first = face(random);
            FAPFrame second = face(random);
            lines.add(set(first) + "\t" + set(second) + "\t" + set((FAPFrame) blend.invoke(blender, first, second)));
        }
        return lines;
    }

    /** Half of the FAPs set, now and then none. */
    static FAPFrame face(Random random) {
        FAPFrame face = new FAPFrame(0);
        boolean none = random.nextInt(20) == 0;
        for (int fap = 1; fap < FAPType.NUMFAPS && !none; fap++) {
            if (random.nextBoolean()) {
                face.applyValue(fap, random.nextInt(2001) - 1000);
            }
        }
        return face;
    }

    static String set(FAPFrame face) {
        List<String> set = new ArrayList<String>();
        for (int fap = 0; fap < FAPType.NUMFAPS; fap++) {
            if (face.getMask(fap)) {
                set.add(fap + "=" + face.getValue(fap));
            }
        }
        return String.join(" ", set);
    }

    /** A model's lines, each at its frame, through its module into a Face Blender that the requests go into too. */
    static class Model implements FaceProbe.Between {
        final List<String> lines;
        final FaceBlender blender = new FaceBlender(FaceProbe.cm);
        final Method tick = FaceProbe.ticks(blender);
        final MODIFF_VQFrame module = module(blender);
        int next = 0;

        Model(List<String> lines) throws Exception {
            this.lines = lines;
        }

        public FAPFramePerformer connect(LipBlender lips) throws Exception {
            blender.addFAPFramePerformer(lips);
            return (FAPFramePerformer) FaceProbe.field(FaceBlender.class, "face2Receiver").get(blender);
        }

        public void tick(int frame) throws Exception {
            for (; next < lines.size(); next++) {
                String[] line = lines.get(next).split("\t");
                if (Integer.parseInt(line[0]) > frame) {
                    break;
                }
                module.loadMODIFF_VQ(line[1]);
            }
            tick.invoke(blender);
        }
    }

    static final int DIRECTIONS = 8;
    static final int MOVEMENTS = 32;

    /**
     * The module's draws, given: its angle goes up and down again in eight movements, so with a new direction after
     * four of them, each has every angle. The pauses, 300 ms and up to 199 more, are all over that range.
     */
    static class Given extends Random {
        int movement = 0;

        @Override
        public int nextInt(int bound) {
            return bound == DIRECTIONS ? movement / 4 : movement++ * 77 % bound;
        }
    }

    /** What the module sends, by itself; then each is realized with `blend` instead of `append`, pause after pause. */
    static void saccades() throws Exception {
        final List<GazeSignal> sent = new ArrayList<GazeSignal>();
        final CountDownLatch all = new CountDownLatch(MOVEMENTS);
        MicrosaccadeFrame module = new MicrosaccadeFrame(FaceProbe.cm);
        FaceProbe.field(MicrosaccadeFrame.class, "random").set(module, new Given());
        module.addSignalPerformer(new SignalPerformer() {
            public void performSignals(List<Signal> signals, ID id, Mode mode) {
                if (sent.size() < MOVEMENTS) {
                    FaceProbe.check(signals.size() == 1 && id.toString().startsWith("idle_Microsaccard")
                            && mode.getCompositionType().name().equals("append"), "not a movement: " + id);
                    sent.add((GazeSignal) signals.get(0));
                    all.countDown();
                }
            }
        });
        JCheckBox enable = (JCheckBox) FaceProbe.field(MicrosaccadeFrame.class, "jCheckBox1").get(module);
        enable.doClick();
        all.await();
        enable.doClick();

        final List<Keyframe> keyframes = new ArrayList<Keyframe>();
        FaceProbe.Probe realizer = new FaceProbe.Probe(FaceProbe.cm);
        realizer.addKeyframePerformer(new KeyframePerformer() {
            public void performKeyframes(List<Keyframe> all, ID id) {
                FaceProbe.check(false, "keyframes without a mode");
            }

            public void performKeyframes(List<Keyframe> all, ID id, Mode mode) {
                keyframes.addAll(all);
            }
        });
        FaceKeyframePerformer performer = FaceProbe.performer();
        AUAPFrameInterpolator timeline = FaceProbe.keysOf(performer);
        FaceProbe.Frames frames = new FaceProbe.Frames();
        Given pauses = new Given();
        double at = FaceProbe.clock.now + FaceProbe.INTO_FRAME;
        int next = (int) (at * 25);
        for (GazeSignal gaze : sent) {
            // The first one comes before the frame of its time is read, the others after it.
            for (; gaze != sent.get(0) && next <= (int) (at * 25); next++) {
                read(timeline, next, frames);
            }
            FaceProbe.clock.now = at;
            keyframes.clear();
            ID id = IDProvider.createID("saccade");
            Mode mode = FaceProbe.mode("blend");
            realizer.performSignals(new ArrayList<Signal>(Collections.<Signal>singletonList(gaze)), id, mode);
            FaceProbe.keys.add("request " + gaze.getOffsetDirection() + "-" + (int) gaze.getOffsetAngle() + " " + at
                    + " " + realizer.start);
            for (Keyframe keyframe : keyframes) {
                FaceProbe.keys.add("au " + (keyframe.getOffset() - realizer.start) + " "
                        + FaceProbe.units(((AUKeyFrame) keyframe).getAus(), " "));
            }
            performer.performKeyframes(new ArrayList<Keyframe>(keyframes), id, mode);
            at = Math.round(at * 1000 + 300 + pauses.nextInt(200)) / 1000.0;
        }
        for (; next <= (int) (at * 25) + 25; next++) {
            read(timeline, next, frames);
        }
    }

    /** What the performer's thread reads at the time of frame `next`; nothing once everything is over. */
    static void read(AUAPFrameInterpolator timeline, int next, FaceProbe.Frames frames) {
        FaceProbe.clock.now = next * 0.04 + FaceProbe.INTO_FRAME;
        if (!timeline.isEmptyAt(next + FaceProbe.LEAD)) {
            for (List<AUAPFrame> read
                    : timeline.getAUAPFramesWithIdAt(next + FaceProbe.LEAD, next + FaceProbe.LEAD + 1).values()) {
                for (AUAPFrame frame : read) {
                    frames.add(FaceProbe.toFap.toFAPFrame(frame));
                }
            }
        }
    }

    /** What FaceProbe's sessions need; false if it is none of them. */
    static boolean faces(String[] args) throws Exception {
        if (args[0].equals("modiff")) {
            FaceProbe.setUp();
            modiff(Files.readAllLines(Paths.get(args[1]), StandardCharsets.UTF_8));
            FaceProbe.write(args[2], FaceProbe.fap);
        } else if (args[0].equals("blend")) {
            FaceProbe.setUp();
            FaceProbe.write(args[1], blend());
        } else if (args[0].equals("chain")) {
            FaceProbe.setUp();
            FaceProbe.stream(Files.readAllLines(Paths.get(args[2]), StandardCharsets.UTF_8),
                    new Model(Files.readAllLines(Paths.get(args[1]), StandardCharsets.UTF_8)));
            FaceProbe.write(args[3] + ".keys", FaceProbe.keys);
            FaceProbe.write(args[3] + ".fap", FaceProbe.fap);
        } else if (args[0].equals("saccades")) {
            FaceProbe.setUp();
            saccades();
            FaceProbe.write(args[1] + ".keys", FaceProbe.keys);
            FaceProbe.write(args[1] + ".fap", FaceProbe.fap);
        } else if (args[0].equals("openface")) {
            openFace(Files.readAllLines(Paths.get(args[1]), StandardCharsets.UTF_8), args[2]);
        } else {
            return false;
        }
        return true;
    }

    /** A number, as long as it names no marker. */
    static double time(TimeMarker marker) {
        BodyProbe.check(marker.concretizeByReferences(), marker + ": no time of its own");
        return marker.getValue();
    }

    /** What OpenFaceOutputStreamZeroMQReader.processLine does with a message, without its socket and its window. */
    static void openFace(List<String> messages, String out) throws Exception {
        List<String> lines = new ArrayList<>();
        try (ServerSocket server = new ServerSocket(0, 1, InetAddress.getByName("localhost"))) {
            OpenFaceFrame.connectToRealTimeGreta("localhost", server.getLocalPort());
            try (Socket model = server.accept();
                    BufferedReader in = new BufferedReader(new InputStreamReader(model.getInputStream()))) {
                while (!OpenFaceFrame.isRealTimeGretaEnabled()) {
                    Thread.sleep(1);
                }
                OpenFaceFrame frame = new OpenFaceFrame();
                for (String message : messages) {
                    if (message.startsWith("HEADER:")) {
                        OpenFaceFrame.readHeader(message.substring(7));
                    } else {
                        frame.readDataLine(message.substring(5));
                        lines.add(in.readLine());
                    }
                }
            }
        }
        Files.write(Paths.get(out), (String.join("\n", lines) + "\n").getBytes(StandardCharsets.UTF_8));
    }

    public static void main(String[] args) {
        try {
            if (!faces(args)) {
                bodies(args);
            }
            System.exit(0); // Greta's threads never stop
        } catch (Throwable e) { // nor would they let the JVM end
            e.printStackTrace();
            System.exit(1);
        }
    }

    static void bodies(String[] args) throws Exception {
        IniManager.getGlobals().setDefinition("./Configurations/Minimal/deterministic.ini");
        BodyProbe.Clock clock = new BodyProbe.Clock();
        Timer.setTimeController(clock);
        Environment environment = new Environment();
        CharacterManager cm = new CharacterManager(environment);
        BodyProbe.check(cm.getValueString("GESTUARY").endsWith("gestuary_camille.xml"), "the character is not Camille");
        cm.setTTS(new Voice());
        if (args[0].equals("documents")) {
            documents(args[1], args[2], cm);
        } else {
            BodyProbe.session(args[1], args[2], Integer.parseInt(args[3]), clock, environment, cm, new Load());
        }
    }
}
