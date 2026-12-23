import greta.auxiliary.tts.azuretts.AzureTTSConstants;
import greta.core.animation.lipmodel.LipModel;
import greta.core.animation.mpeg4.MPEG4Animatable;
import greta.core.animation.mpeg4.fap.FAPFrame;
import greta.core.animation.mpeg4.fap.FAPFramePerformer;
import greta.core.animation.mpeg4.fap.FAPType;
import greta.core.animation.mpeg4.fap.filters.LipBlender;
import greta.core.behaviorrealizer.ClientPhoneme;
import greta.core.behaviorrealizer.Realizer;
import greta.core.keyframes.Keyframe;
import greta.core.keyframes.KeyframePerformer;
import greta.core.keyframes.PhonemSequence;
import greta.core.keyframes.face.AUAPFrameInterpolator;
import greta.core.keyframes.face.AUKeyFrame;
import greta.core.keyframes.face.FaceKeyframePerformer;
import greta.core.keyframes.face.SimpleAUPerformer;
import greta.core.repositories.AUAPFrame;
import greta.core.repositories.AUExpression;
import greta.core.repositories.AUItem;
import greta.core.repositories.FaceLibrary;
import greta.core.signals.BMLTranslator;
import greta.core.signals.FaceSignal;
import greta.core.signals.GazeSignal;
import greta.core.signals.Signal;
import greta.core.signals.SpeechSignal;
import greta.core.signals.gesture.GestureSignal;
import greta.core.util.CharacterManager;
import greta.core.util.IniManager;
import greta.core.util.Mode;
import greta.core.util.enums.CompositionType;
import greta.core.util.enums.Side;
import greta.core.util.environment.Environment;
import greta.core.util.id.ID;
import greta.core.util.id.IDProvider;
import greta.core.util.speech.Phoneme;
import greta.core.util.speech.Phoneme.PhonemeType;
import greta.core.util.time.TimeController;
import greta.core.util.time.Timer;
import greta.core.util.xml.XML;
import greta.core.util.xml.XMLParser;
import greta.core.util.xml.XMLTree;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.Collections;
import java.util.HashSet;
import java.util.IdentityHashMap;
import java.util.List;
import java.util.Map;
import java.util.Random;
import java.util.Set;
import java.util.concurrent.atomic.AtomicInteger;

/**
 * Records what Greta's own classes compute for the face and the lips: BML → Realizer → FaceKeyframePerformer and
 * SimpleAUPerformer, LipModel → LipBlender, with a hand-driven clock and no port. Started by record.py, from bin/; the
 * formats are in record.py.
 *
 *   FaceProbe session LIST OUT   the requests of LIST, each on its own, one per line: name, tab, when, tab, BML file, or
 *                                "rest" for what a cancel plays, or "-" for none, tab, file of additions, tab, mode
 *                                (blend, append or replace, these two only in a stream); "when" is "@ms" (that many
 *                                ms into a second, once the previous request is over) or "+s" (s seconds after the
 *                                start of the previous one). Writes OUT.keys, OUT.fap
 *   FaceProbe tension LIST OUT   the same, with the lip tension of default.ini instead of the character's
 *   FaceProbe stream LIST OUT    the same requests one after the other in one timeline, through the lip blender
 *   FaceProbe timeline OUT       scripts on AUAPFrameInterpolator
 *   FaceProbe data OUT           the face library, and the FAPs of each action unit
 *
 * A file of additions holds what the BML cannot carry: "set SIGNAL reference|tmp|start VALUE", and per speech
 * "phonemes TYPE:SECONDS …", TYPE being a viseme id of Azure or a PhonemeType.
 */
public class FaceProbe {

    /** Greta's clock; moves only when told, and counts how often one thread reads it. */
    static class Clock implements TimeController {
        volatile double now = 100;
        volatile Thread watched;
        final AtomicInteger reads = new AtomicInteger();

        public long getTimeMillis() {
            return (long) (getTime() * 1000);
        }

        public void setTimeMillis(long ms) {
        }

        public double getTime() {
            if (Thread.currentThread() == watched) {
                reads.incrementAndGet();
            }
            return now;
        }

        public void setTime(double s) {
        }

        public void sleep(long ms) {
            try {
                Thread.sleep(Math.max(0, ms));
            } catch (InterruptedException e) {
                throw new IllegalStateException(e);
            }
        }
    }

    /** Captures absoluteStartTime and lastKeyFrameTime instead of registering the callbacks. */
    static class Probe extends Realizer {
        double start;
        double end;

        Probe(CharacterManager cm) {
            super(cm);
        }

        @Override
        public synchronized void addAnimation(ID id, double s, double e) {
            start = s;
            end = e;
        }
    }

    /** Hands over the frames of each speech instead of storing them for its thread. */
    static class Lips extends LipModel {
        final List<List<FAPFrame>> speeches = new ArrayList<List<FAPFrame>>();

        Lips(CharacterManager cm) {
            super(cm);
        }

        @Override
        public void updateFrames(List<FAPFrame> frames, ID id, Mode mode) {
            speeches.add(new ArrayList<FAPFrame>(frames));
        }
    }

    static final double INTO_FRAME = 0.013;
    /** The lead of the face decided for the port; Java's threads give 3 to 5. */
    static final int LEAD = 4;

    static Clock clock;
    static CharacterManager cm;
    static SimpleAUPerformer toFap;
    /** The files being written. */
    static final List<String> keys = new ArrayList<String>();
    static final List<String> fap = new ArrayList<String>();

    public static void main(String[] args) {
        try {
            run(args);
            System.exit(0); // Greta's threads never stop
        } catch (Throwable e) { // nor would they let the JVM end
            e.printStackTrace();
            System.exit(1);
        }
    }

    /** Greta's environment, its clock at 100 s. */
    static void setUp() throws Exception {
        IniManager.getGlobals().setDefinition("./Configurations/Minimal/deterministic.ini");
        clock = new Clock();
        Timer.setTimeController(clock);
        Environment environment = new Environment();
        cm = new CharacterManager(environment);
        check(cm.getValueString("GESTUARY").endsWith("gestuary_camille.xml"), "the character is not Camille");
        environment.addNode(new MPEG4Animatable(cm));
        toFap = new SimpleAUPerformer(cm);
    }

    static void run(String[] args) throws Exception {
        setUp();
        if (args[0].equals("data")) {
            write(args[1], data());
        } else if (args[0].equals("timeline")) {
            write(args[1], timeline());
        } else {
            if (args[0].equals("stream")) {
                stream(Files.readAllLines(Paths.get(args[1]), StandardCharsets.UTF_8), null);
            } else {
                session(Files.readAllLines(Paths.get(args[1]), StandardCharsets.UTF_8), args[0].equals("tension"));
            }
            write(args[2] + ".keys", keys);
            write(args[2] + ".fap", fap);
        }
    }

    static void check(boolean right, String message) {
        if (!right) {
            System.err.println("FaceProbe: " + message);
            System.exit(1);
        }
    }

    static void write(String path, List<String> lines) throws Exception {
        Files.write(Paths.get(path), (String.join("\n", lines) + "\n").getBytes(StandardCharsets.UTF_8));
    }

    static Field field(Class<?> type, String name) throws Exception {
        Field field = type.getDeclaredField(name);
        field.setAccessible(true);
        return field;
    }

    // ---- requests ----

    /** What a cancel plays (CancelableFMLReceiver.cancelNow), with the character's REST_POSE. */
    static List<Signal> restPose() {
        GestureSignal rest = new GestureSignal("cancelRestPose");
        rest.setReference("rest=along");
        rest.getStart().setValue(0);
        return new ArrayList<Signal>(Collections.<Signal>singletonList(rest));
    }

    static Mode mode(String name) {
        Mode mode = BMLTranslator.getDefaultBMLMode();
        mode.setCompositionType(name);
        check(mode.getCompositionType().name().equals(name), "no mode " + name);
        return mode;
    }

    /** One request on its way through the realizer. */
    static class Request {
        final String name;
        final String when;
        final XMLTree bml;
        final boolean rest;
        final List<String> additions;
        final ID id;
        double start;
        double end;
        final Mode mode;
        List<Keyframe> keyframes = new ArrayList<Keyframe>();

        Request(String line) throws Exception {
            String[] fields = line.split("\t");
            name = fields[0];
            when = fields[1];
            XMLParser parser = XML.createParser();
            parser.setValidating(false);
            rest = fields[2].equals("rest");
            bml = rest || fields[2].equals("-") ? null : parser.parseBuffer(
                    new String(Files.readAllBytes(Paths.get(fields[2])), StandardCharsets.UTF_8));
            additions = Files.readAllLines(Paths.get(fields[3]), StandardCharsets.UTF_8);
            mode = mode(fields[4]);
            id = IDProvider.createID(name);
        }

        double clock(double end, double previous) {
            double number = Double.parseDouble(when.substring(1));
            return when.startsWith("@") ? Math.floor(end) + 2 + number / 1000 : previous + number;
        }

        /** Fills keyframes, start and end, at the clock's time, and writes the request into `keys`. */
        void realize(final Probe realizer) {
            List<List<Phoneme>> spoken = new ArrayList<List<Phoneme>>();
            List<String> set = new ArrayList<String>();
            for (String line : additions) {
                if (line.startsWith("phonemes ")) {
                    spoken.add(phonemes(line.substring("phonemes ".length()).split(" ")));
                } else {
                    set.add(line);
                }
            }
            if (bml == null && !rest) {
                start = clock.now;
                for (List<Phoneme> phonemes : spoken) {
                    keyframes.add(new PhonemSequence(name, phonemes, start));
                }
                end = start;
            } else {
                List<Signal> signals = rest ? restPose() : BMLTranslator.BMLToSignals(bml, cm);
                int speeches = 0;
                for (Signal signal : signals) {
                    if (signal instanceof SpeechSignal) {
                        for (Phoneme phoneme : spoken.get(speeches++)) {
                            ((SpeechSignal) signal).addPhonem(phoneme);
                        }
                    }
                }
                check(speeches == spoken.size(), name + ": " + speeches + " speeches");
                for (String line : set) {
                    set(signals, line.split(" "));
                }
                KeyframePerformer taker = new KeyframePerformer() {
                    public void performKeyframes(List<Keyframe> all, ID id) {
                        check(false, "keyframes without a mode");
                    }

                    public void performKeyframes(List<Keyframe> all, ID id, Mode mode) {
                        keyframes.addAll(all);
                    }
                };
                realizer.addKeyframePerformer(taker);
                realizer.start = Double.NaN;
                realizer.performSignals(signals, id, mode);
                realizer.removeKeyframePerformer(taker);
                check(!Double.isNaN(realizer.start), name + ": no start");
                for (Signal signal : signals) {
                    check(!(signal instanceof FaceSignal) || ((FaceSignal) signal).isScheduled(),
                            name + ": " + signal.getId() + " is not scheduled");
                }
                start = realizer.start;
                end = Math.max(realizer.end, start);
            }
            boolean blended = mode.getCompositionType() == CompositionType.blend;
            keys.add("request " + name + " " + clock.now + " " + start
                    + (blended ? "" : " " + mode.getCompositionType()));
            keys.addAll(set);
            for (Keyframe keyframe : keyframes) { // before the lip model, which adds pauses to the list it gets
                double offset = keyframe.getOffset() - start;
                if (keyframe instanceof PhonemSequence) {
                    StringBuilder line = new StringBuilder("phonemes " + offset);
                    double length = 0;
                    for (Phoneme phoneme : ((PhonemSequence) keyframe).getPhonems()) {
                        line.append(' ').append(phoneme.getPhonemeType()).append(':').append(phoneme.getDuration());
                        length += phoneme.getDuration();
                    }
                    keys.add(line.toString());
                    end = Math.max(end, keyframe.getOffset() + length);
                } else if (keyframe instanceof AUKeyFrame) {
                    keys.add(("au " + offset + " " + units(((AUKeyFrame) keyframe).getAus(), " ")).trim());
                }
            }
        }

        static List<Phoneme> phonemes(String[] words) {
            List<Phoneme> phonemes = new ArrayList<Phoneme>();
            for (String word : words) {
                String[] parts = word.split(":");
                PhonemeType type;
                if (Character.isDigit(parts[0].charAt(0))) { // as AzureTTS.compute() does
                    type = new ClientPhoneme().convertIPAPhoneme2GretaPhoneme(
                            AzureTTSConstants.visemeId2IPAPhoneme.get(parts[0]));
                    type = type == PhonemeType.h ? PhonemeType.a : type;
                    check(type != null, "viseme " + parts[0]);
                } else {
                    type = PhonemeType.valueOf(parts[0]);
                }
                phonemes.add(new Phoneme(type, Double.parseDouble(parts[1])));
            }
            return phonemes;
        }

        /** `set <signal> <what> <value>`; Java adds the lexeme to the id of a face. */
        static void set(List<Signal> signals, String[] words) {
            for (Signal signal : signals) {
                if (!(signal instanceof FaceSignal ? signal.getId().startsWith(words[1])
                        : signal.getId().equals(words[1]))) {
                    continue;
                }
                if (words[2].equals("reference")) {
                    ((GazeSignal) signal).setReference(words[3]);
                } else if (words[2].equals("tmp")) {
                    ((FaceSignal) signal).setTMP(Double.parseDouble(words[3]));
                } else {
                    check(words[2].equals("start"), "set " + words[2]);
                    signal.getStart().setValue(Double.parseDouble(words[3]));
                }
                return;
            }
            check(false, "no signal " + words[1]);
        }
    }

    /** The marked action units: `<AU><r|l>=<value>`. */
    static String units(AUAPFrame frame, String separator) {
        List<String> units = new ArrayList<String>();
        for (int unit = 1; unit <= AUAPFrame.NUM_OF_AUS; unit++) {
            if (frame.getAUAPrightMask(unit)) {
                units.add(unit + "r=" + frame.getAUAPrightValue(unit));
            }
            if (frame.getAUAPleftMask(unit)) {
                units.add(unit + "l=" + frame.getAUAPleftValue(unit));
            }
        }
        return String.join(separator, units);
    }

    /** Writes frames into `fap`, the set of channels only when it changes. */
    static class Frames {
        String channels;

        void add(FAPFrame frame) {
            StringBuilder set = new StringBuilder("channels");
            StringBuilder values = new StringBuilder().append(frame.getFrameNumber());
            check(!frame.getMask(0), "channel 0 is set");
            for (int c = 1; c < FAPType.NUMFAPS; c++) {
                if (frame.getMask(c)) {
                    set.append(' ').append(c);
                    values.append(' ').append(frame.getValue(c));
                }
            }
            if (!set.toString().equals(channels)) {
                channels = set.toString();
                fap.add(channels);
            }
            fap.add(values.toString());
        }
    }

    /** A performer whose thread, which reads the same keys and clears units in them, has ended. */
    static FaceKeyframePerformer performer() throws Exception {
        Set<Thread> before = Thread.getAllStackTraces().keySet();
        FaceKeyframePerformer performer = new FaceKeyframePerformer(cm);
        Set<Thread> started = new HashSet<Thread>(Thread.getAllStackTraces().keySet());
        started.removeAll(before);
        check(started.size() == 1, "the performer started " + started.size() + " threads");
        field(FaceKeyframePerformer.class, "interpolate").setBoolean(performer, false);
        started.iterator().next().join();
        return performer;
    }

    static AUAPFrameInterpolator keysOf(FaceKeyframePerformer performer) throws Exception {
        return (AUAPFrameInterpolator) field(FaceKeyframePerformer.class, "interpolator").get(performer);
    }

    /** Each request on an empty timeline, read frame by frame from its start, and the frames of its speeches. */
    static void session(List<String> list, boolean tension) throws Exception {
        Probe realizer = new Probe(cm);
        FaceKeyframePerformer performer = performer();
        AUAPFrameInterpolator timeline = keysOf(performer);
        Lips lips = new Lips(cm);
        check(LipModel.BaseTensionSup == 0 && LipModel.BaseTensionInf == 0, "Camille's lip tension is not 0");
        if (tension) {
            LipModel.BaseTensionSup = (float) Double.parseDouble(cm.getDefaultValueString("BASETENSIONSUP"));
            LipModel.BaseTensionInf = (float) Double.parseDouble(cm.getDefaultValueString("BASETENSIONINF"));
            check(LipModel.BaseTensionSup != 0 && LipModel.BaseTensionInf != 0, "no lip tension in default.ini");
        }
        double end = clock.now;
        double previous = clock.now;
        for (String line : list) {
            Request request = new Request(line);
            clock.now = request.clock(end, previous);
            previous = clock.now;
            check(request.mode.getCompositionType() == CompositionType.blend, request.name + ": not to be blended");
            request.realize(realizer);
            end = request.end;
            fap.add("request " + request.name + " " + clock.now + " " + request.start);

            timeline.clear();
            performer.performKeyframes(new ArrayList<Keyframe>(request.keyframes), request.id, request.mode);
            Frames frames = new Frames();
            fap.add("face");
            for (int n = (int) (request.start * 25); !timeline.isEmptyAt(n); n++) {
                for (List<AUAPFrame> read : timeline.getAUAPFramesWithIdAt(n, n + 1).values()) {
                    for (AUAPFrame frame : read) {
                        frames.add(toFap.toFAPFrame(frame));
                    }
                }
            }
            lips.speeches.clear();
            lips.performKeyframes(request.keyframes, request.id, request.mode);
            for (List<FAPFrame> speech : lips.speeches) {
                fap.add("lips");
                frames = new Frames();
                for (FAPFrame frame : speech) {
                    frames.add(frame);
                }
            }
        }
    }

    /** Another source of faces, between those of the requests and the lip blender. */
    interface Between {
        /** Where the faces of the requests go now, and where its own are to go. */
        FAPFramePerformer connect(LipBlender blender) throws Exception;

        /** Once per frame, after the faces of the requests. */
        void tick(int frame) throws Exception;
    }

    /** A blender whose thread has ended: tick() is called by hand. */
    static Method ticks(Object blender) throws Exception {
        Thread ticker = (Thread) field(blender.getClass(), "blender").get(blender);
        field(ticker.getClass(), "end").setBoolean(ticker, true);
        ticker.join();
        Method tick = blender.getClass().getDeclaredMethod("tick");
        tick.setAccessible(true);
        return tick;
    }

    /**
     * The whole chain, one tick of the lip blender per frame number, INTO_FRAME s into each: the lip model's own thread
     * looks at the clock, the timeline is read LEAD frames ahead as the performer's thread does, then the blender
     * ticks. The first request comes before the tick of its frame, the others after it. With another source, which may
     * be null, the frames begin before the first request.
     */
    static void stream(List<String> list, Between between) throws Exception {
        final Map<ID, String> names = new IdentityHashMap<ID, String>();
        Probe realizer = new Probe(cm);
        FaceKeyframePerformer performer = performer();
        AUAPFrameInterpolator timeline = keysOf(performer);
        LipModel lips = new LipModel(cm);
        clock.watched = lips;
        LipBlender blender = new LipBlender(cm);
        Method tick = ticks(blender);
        FAPFramePerformer faces = between == null ? blender : between.connect(blender);
        lips.addFAPFramePerformer((FAPFramePerformer) field(LipBlender.class, "lipReceiver").get(blender));
        final Frames frames = new Frames();
        blender.addFAPFramePerformer(new FAPFramePerformer() {
            String last;

            public void performFAPFrames(List<FAPFrame> all, ID id) {
                for (FAPFrame frame : all) {
                    performFAPFrame(frame, id);
                }
            }

            public void performFAPFrame(FAPFrame frame, ID id) {
                String name = names.containsKey(id) ? names.get(id) : "-";
                if (!name.equals(last)) {
                    fap.add("out " + name);
                    last = name;
                }
                frames.add(frame);
            }
        });

        double end = clock.now;
        double previous = clock.now;
        int next = between == null ? -1 : (int) (clock.now * 25);
        for (int i = 0; i <= list.size(); i++) {
            Request request = i < list.size() ? new Request(list.get(i)) : null;
            double until = request == null ? end + 2 : request.clock(end, previous);
            next = next < 0 ? (int) (until * 25) : next;
            for (; (i > 0 || between != null) && next <= (int) (until * 25); next++) {
                clock.now = next * 0.04 + INTO_FRAME;
                check((int) (clock.now * 25) == next, "frame " + next);
                int seen = clock.reads.get();
                while (clock.reads.get() == seen) {
                    Thread.sleep(1);
                }
                synchronized (lips) { // it looks and sends under this lock
                }
                if (!timeline.isEmptyAt(next + LEAD)) {
                    for (Map.Entry<ID, List<AUAPFrame>> read
                            : timeline.getAUAPFramesWithIdAt(next + LEAD, next + LEAD + 1).entrySet()) {
                        ID id = read.getKey() == null ? IDProvider.createID("AU Interpolation") : read.getKey();
                        for (AUAPFrame frame : read.getValue()) {
                            faces.performFAPFrame(toFap.toFAPFrame(frame), id);
                        }
                    }
                }
                if (between != null) {
                    between.tick(next);
                }
                tick.invoke(blender);
            }
            if (request != null) {
                clock.now = until;
                previous = until;
                names.put(request.id, request.name);
                request.realize(realizer);
                performer.performKeyframes(new ArrayList<Keyframe>(request.keyframes), request.id, request.mode);
                lips.performKeyframes(request.keyframes, request.id, request.mode);
                end = Math.max(end, request.end);
            }
        }
    }

    // ---- the timeline alone ----

    static final int SCRIPTS = 40;
    static final int READS = 70;
    static final int[] SOME_UNITS = {1, 4, 12, 64};

    /**
     * Requests blended at any moment into one timeline that is read LEAD frames ahead of the clock: their keys lie
     * before, on, between and after those that are there, some at the same time, some out of order.
     */
    static List<String> timeline() {
        List<String> lines = new ArrayList<String>();
        for (int script = 1; script <= SCRIPTS; script++) {
            Random random = new Random(script);
            AUAPFrameInterpolator timeline = new AUAPFrameInterpolator();
            Map<ID, String> names = new IdentityHashMap<ID, String>();
            lines.add("script " + script);
            for (int now = 0; now < READS; now++) {
                clock.now = now * 0.04 + INTO_FRAME;
                if (now == 0 || random.nextInt(12) == 0) {
                    String name = random.nextInt(6) == 0 ? "-" : "r" + (names.size() + 1);
                    ID id = name.equals("-") ? null : IDProvider.createID(name);
                    if (id != null) {
                        names.put(id, name);
                    }
                    lines.add("blend " + name + blend(timeline, id, now, random));
                }
                int frame = now + LEAD;
                String head = "read " + frame + " " + clock.now + " ";
                if (timeline.isEmptyAt(frame)) {
                    lines.add(head + "none");
                    continue;
                }
                Map<ID, List<AUAPFrame>> read = timeline.getAUAPFramesWithIdAt(frame, frame + 1);
                check(read.size() == 1, "more than one id for a frame");
                for (Map.Entry<ID, List<AUAPFrame>> entry : read.entrySet()) {
                    lines.add((head + (entry.getKey() == null ? "-" : names.get(entry.getKey())) + " "
                            + units(entry.getValue().get(0), ",")).trim());
                }
            }
        }
        return lines;
    }

    static String blend(AUAPFrameInterpolator timeline, ID id, int now, Random random) {
        List<AUAPFrame> segment = new ArrayList<AUAPFrame>();
        int frame = now + (random.nextBoolean() ? 0 : random.nextInt(10));
        for (int count = 1 + random.nextInt(5); count > 0; count--) {
            AUAPFrame key = new AUAPFrame(frame);
            for (int unit : SOME_UNITS) {
                double value = random.nextInt(13) / 10.0;
                switch (random.nextInt(5)) {
                    case 0:
                    case 1:
                        key.setAUAPboth(unit, value);
                        break;
                    case 2:
                        key.setAUAPright(unit, value);
                        break;
                    case 3:
                        key.setAUAPleft(unit, value);
                        break;
                    default:
                        break;
                }
            }
            segment.add(key);
            frame += random.nextInt(9) - 1;
        }
        StringBuilder text = new StringBuilder();
        for (AUAPFrame key : segment) { // before the blend, which sorts them
            text.append(' ').append(key.getFrameNumber()).append(':').append(units(key, ","));
        }
        timeline.blendSegment(segment, id);
        return text.toString();
    }

    // ---- data ----

    static List<String> data() {
        List<String> lines = new ArrayList<String>();
        FaceLibrary library = new FaceLibrary(cm);
        Set<String> seen = new HashSet<String>();
        for (AUExpression each : library.getAll()) {
            if (!seen.add(each.getParamName().toLowerCase())) {
                continue;
            }
            List<String> units = new ArrayList<String>();
            for (AUItem item : library.get(each.getParamName()).getActionUnits()) {
                if (item.getSide() != Side.LEFT) {
                    units.add(item.getAUnum() + "r=" + item.getIntensity());
                }
                if (item.getSide() != Side.RIGHT) {
                    units.add(item.getAUnum() + "l=" + item.getIntensity());
                }
            }
            lines.add("expression\t" + each.getParamName() + "\t" + String.join(" ", units));
        }
        for (int unit = 1; unit <= AUAPFrame.NUM_OF_AUS; unit++) {
            for (Side side : new Side[] {Side.RIGHT, Side.LEFT}) {
                for (double intensity : new double[] {1, 0.333, 2.5}) {
                    AUAPFrame frame = new AUAPFrame(0);
                    frame.setAUAP(unit, intensity, side);
                    FAPFrame faps = toFap.toFAPFrame(frame);
                    List<String> set = new ArrayList<String>();
                    for (int c = 0; c < FAPType.NUMFAPS; c++) {
                        if (faps.getMask(c)) {
                            set.add(c + "=" + faps.getValue(c));
                        }
                    }
                    lines.add("unit\t" + units(frame, "").replace("=", "\t") + "\t" + String.join(" ", set));
                }
            }
        }
        return lines;
    }
}
