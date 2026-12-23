import greta.core.animation.Joint;
import greta.core.animation.Mass;
import greta.core.animation.Skeleton;
import greta.core.animation.body.ArmIKsolver;
import greta.core.animation.mpeg4.MPEG4Animatable;
import greta.core.animation.mpeg4.bap.BAPFrame;
import greta.core.animation.mpeg4.bap.BAPFramePerformer;
import greta.core.animation.mpeg4.bap.BAPType;
import greta.core.animation.mpeg4.bap.JointType;
import greta.core.animation.performer.AnimationKeyframePerformer;
import greta.core.animation.performer.SymbolicConverter;
import greta.core.behaviorrealizer.Realizer;
import greta.core.keyframes.GestureKeyframe;
import greta.core.keyframes.HeadKeyframe;
import greta.core.keyframes.Keyframe;
import greta.core.keyframes.KeyframePerformer;
import greta.core.keyframes.ShoulderKeyframe;
import greta.core.keyframes.TorsoKeyframe;
import greta.core.repositories.HandShape;
import greta.core.repositories.HandShapeLibrary;
import greta.core.repositories.HeadIntervals;
import greta.core.repositories.TorsoIntervals;
import greta.core.signals.BMLTranslator;
import greta.core.signals.Signal;
import greta.core.signals.SpineDirection;
import greta.core.signals.gesture.GestureSignal;
import greta.core.signals.gesture.Hand;
import greta.core.signals.gesture.UniformPosition;
import greta.core.util.CharacterManager;
import greta.core.util.IniManager;
import greta.core.util.Mode;
import greta.core.util.enums.Side;
import greta.core.util.enums.interruptions.ReactionType;
import greta.core.util.environment.Environment;
import greta.core.util.id.ID;
import greta.core.util.id.IDProvider;
import greta.core.util.math.Quaternion;
import greta.core.util.math.Vec3d;
import greta.core.util.time.TimeController;
import greta.core.util.time.Timer;
import greta.core.util.xml.XML;
import greta.core.util.xml.XMLParser;
import greta.core.util.xml.XMLTree;
import java.io.File;
import java.io.PrintWriter;
import java.lang.reflect.Field;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.Collections;
import java.util.IdentityHashMap;
import java.util.List;
import java.util.Map;
import java.util.Random;
import java.util.SortedMap;
import java.util.TreeMap;
import java.util.TreeSet;

/**
 * Records what Greta's own classes compute for the body: BML → Realizer → AnimationKeyframePerformer and an MPEG4
 * Animatable (which the gaze reads the neck from), with a hand-driven clock and no port. Started by record.py, from
 * bin/; the formats are in record.py.
 *
 *   BodyProbe session LIST OUT EVERY   the requests of LIST, one per line: name, tab, when, tab, BML file or
 *                                      "rest" for what a cancel plays, tab, mode; "when" is "@ms" (that many ms into a
 *                                      second, once the previous request is over) or "+s" (s seconds after the clock of
 *                                      the previous one); the mode is blend, append, replace, halt or overlap. Writes
 *                                      OUT.kf, OUT.bap (each EVERYth frame of a request)
 *   BodyProbe math OUT                 the quaternion methods of the body path
 *   BodyProbe ik OUT                   the arm IK, on the character's skeleton
 *   BodyProbe data OUT                 the character's data files as Greta reads them, and the joints' BAP channels
 */
public class BodyProbe {

    /** Greta's clock; moves only when told. */
    static class Clock implements TimeController {
        volatile double now = 100;

        public long getTimeMillis() {
            return (long) (now * 1000);
        }

        public void setTimeMillis(long ms) {
        }

        public double getTime() {
            return now;
        }

        public void setTime(double s) {
        }

        public void sleep(long ms) {
            try {
                Thread.sleep(ms);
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

    /** One line about a keyframe; its time is made relative once the realizer has told the request's start. */
    static class Row {
        final String kind;
        final double time;
        final String rest;

        Row(String kind, double time, String rest) {
            this.kind = kind;
            this.time = time;
            this.rest = rest;
        }
    }

    static class Request {
        String name;
        String mode;
        double clock;
        double start;
        String thrown;
        /** The offsets of the first and the last keyframe, whatever they move. */
        double[] extent;
        final List<Row> keyframes = new ArrayList<Row>();
        final List<BAPFrame> frames = Collections.synchronizedList(new ArrayList<BAPFrame>());
    }

    public static void main(String[] args) throws Exception {
        if (args[0].equals("math")) {
            write(args[1], math());
        } else {
            IniManager.getGlobals().setDefinition("./Configurations/Minimal/deterministic.ini");
            Clock clock = new Clock();
            Timer.setTimeController(clock);
            Environment environment = new Environment();
            CharacterManager cm = new CharacterManager(environment);
            check(cm.getValueString("GESTUARY").endsWith("gestuary_camille.xml"), "the character is not Camille");
            if (args[0].equals("ik")) {
                write(args[1], ik(new SymbolicConverter(cm).getOriginalSkeleton()));
            } else if (args[0].equals("data")) {
                write(args[1], data(new SymbolicConverter(cm)));
            } else {
                session(args[1], args[2], Integer.parseInt(args[3]), clock, environment, cm, new Bml());
            }
        }
        System.exit(0); // Greta's threads never stop
    }

    static void check(boolean right, String message) {
        if (!right) {
            System.err.println("BodyProbe: " + message);
            System.exit(1);
        }
    }

    static void write(String path, List<String> lines) throws Exception {
        Files.write(Paths.get(path), (String.join("\n", lines) + "\n").getBytes(StandardCharsets.UTF_8));
    }

    static String numbers(String separator, double... values) {
        StringBuilder text = new StringBuilder();
        for (double value : values) {
            text.append(text.length() == 0 ? "" : separator).append(value);
        }
        return text.toString();
    }

    static double[] of(Quaternion q) {
        return new double[] {q.x(), q.y(), q.z(), q.w()};
    }

    static double[] of(Vec3d v) {
        return new double[] {v.x(), v.y(), v.z()};
    }

    // ---- requests ----

    /** How the third field of a line becomes signals for the realizer. */
    interface Way {
        void play(String what, Realizer realizer, CharacterManager cm, ID id, Mode mode) throws Exception;
    }

    /** A BML file, or "rest". */
    static class Bml implements Way {
        public void play(String what, Realizer realizer, CharacterManager cm, ID id, Mode mode) throws Exception {
            List<Signal> signals;
            if (what.equals("rest")) {
                signals = restPose();
            } else {
                XMLParser parser = XML.createParser();
                parser.setValidating(false);
                XMLTree bml = parser.parseBuffer(
                        new String(Files.readAllBytes(Paths.get(what)), StandardCharsets.UTF_8));
                signals = BMLTranslator.BMLToSignals(bml, cm);
            }
            realizer.performSignals(signals, id, mode);
        }
    }

    static void session(String list, String out, int every, Clock clock, Environment environment, CharacterManager cm,
            Way way) throws Exception {
        MPEG4Animatable agent = new MPEG4Animatable(cm);
        environment.addNode(agent);
        AnimationKeyframePerformer body = new AnimationKeyframePerformer(cm);
        final Map<ID, Request> byId = Collections.synchronizedMap(new IdentityHashMap<ID, Request>());
        body.addBAPFramePerformer(agent);
        body.addBAPFramePerformer(new BAPFramePerformer() {
            public void performBAPFrames(List<BAPFrame> frames, ID id) {
                for (BAPFrame frame : frames) {
                    performBAPFrame(frame, id);
                }
            }

            public void performBAPFrame(BAPFrame frame, ID id) {
                byId.get(id).frames.add(frame.clone());
            }
        });
        final Probe realizer = new Probe(cm);
        final Request[] current = new Request[1];
        // Before the body: its TCB writes into the keyframes' positions.
        realizer.addKeyframePerformer(new KeyframePerformer() {
            public void performKeyframes(List<Keyframe> keyframes, ID id) {
                check(false, "keyframes without a mode");
            }

            public void performKeyframes(List<Keyframe> keyframes, ID id, Mode mode) {
                if (!keyframes.isEmpty()) {
                    current[0].extent = new double[] {keyframes.get(0).getOffset(),
                        keyframes.get(keyframes.size() - 1).getOffset()};
                }
                describe(keyframes, current[0].keyframes);
            }
        });
        realizer.addKeyframePerformer(body);

        List<Request> requests = new ArrayList<Request>();
        double end = clock.now;
        double previous = clock.now;
        for (String line : Files.readAllLines(Paths.get(list), StandardCharsets.UTF_8)) {
            String[] fields = line.split("\t");
            Request request = new Request();
            request.name = fields[0];
            request.mode = fields[3];
            if (fields[1].startsWith("@")) {
                advance(end + 1, clock, body);
                request.clock = Math.floor(end) + 2 + Double.parseDouble(fields[1].substring(1)) / 1000;
            } else {
                request.clock = previous + Double.parseDouble(fields[1].substring(1));
            }
            advance(request.clock, clock, body);
            previous = request.clock;
            Mode mode = mode(request.mode);
            ID id = IDProvider.createID("probe");
            byId.put(id, request);
            current[0] = request;
            realizer.start = Double.NaN;
            try {
                way.play(fields[2], realizer, cm, id, mode);
                request.start = realizer.start;
                check(!Double.isNaN(request.start), request.name + ": no start");
                end = Math.max(end, realizer.end);
                if (mode.getReactionType() != ReactionType.NONE) { // its frames may go on after its last keyframe
                    end = Math.max(end, lastFrame(body) / 25.0);
                }
            } catch (RuntimeException e) {
                request.thrown = e.getClass().getName();
                end = Math.max(end, request.clock);
            }
            requests.add(request);
        }
        advance(end + 1, clock, body);

        List<String> kf = new ArrayList<String>();
        List<String> bap = new ArrayList<String>();
        for (Request request : requests) {
            String head = "request " + request.name + " " + request.clock + " ";
            String mode = request.mode.equals("blend") ? "" : " " + request.mode;
            if (request.thrown != null) {
                check(request.frames.isEmpty() && request.keyframes.isEmpty(), request.name + ": threw, but gave data");
                kf.add(head + "-" + mode);
                kf.add("throws " + request.thrown);
                bap.add(head + "-" + mode);
                bap.add("throws " + request.thrown);
                continue;
            }
            kf.add(head + request.start + mode);
            if (request.extent != null) {
                kf.add("extent\t" + (request.extent[0] - request.start) + "\t"
                        + (request.extent[1] - request.start));
            }
            for (Row row : request.keyframes) {
                kf.add(row.kind + "\t" + (row.time - request.start) + "\t" + row.rest);
            }
            bap.add(head + request.start + mode);
            bap.add("frames " + request.frames.size() + " every " + every);
            String channels = null;
            for (int i = 0; i < request.frames.size(); i += every) {
                BAPFrame frame = request.frames.get(i);
                StringBuilder set = new StringBuilder("channels");
                StringBuilder values = new StringBuilder().append(frame.getFrameNumber());
                for (int c = 1; c < BAPType.NUMBAPS; c++) { // 0 is null_bap, never sent
                    if (frame.getMask(c)) {
                        set.append(' ').append(c);
                        values.append(' ').append(frame.getValue(c));
                    }
                }
                if (!set.toString().equals(channels)) {
                    channels = set.toString();
                    bap.add(channels);
                }
                bap.add(values.toString());
            }
        }
        write(out + ".kf", kf);
        write(out + ".bap", bap);
    }

    /** What a cancel plays (CancelableFMLReceiver.cancelNow), with the character's REST_POSE. */
    static List<Signal> restPose() {
        GestureSignal rest = new GestureSignal("cancelRestPose");
        rest.setReference("rest=along");
        rest.getStart().setValue(0);
        return new ArrayList<Signal>(Collections.<Signal>singletonList(rest));
    }

    /** `blend`, `append`, `replace`, or a reaction, which only `replace` has. */
    static Mode mode(String name) {
        Mode mode = BMLTranslator.getDefaultBMLMode();
        boolean reacts = name.equals("halt") || name.equals("overlap");
        mode.setCompositionType(reacts ? "replace" : name);
        mode.setReactionType(reacts ? name : "none");
        check(reacts || mode.getCompositionType().name().equals(name), "no mode " + name);
        return mode;
    }

    @SuppressWarnings("unchecked")
    static SortedMap<Integer, ID> waiting(AnimationKeyframePerformer body) throws Exception {
        Object blender = field(AnimationKeyframePerformer.class, "be").get(body);
        return (SortedMap<Integer, ID>) field(blender.getClass(), "requestIds").get(blender);
    }

    /** The number of the last frame that waits; the clock stands still, so none is taken meanwhile. */
    static int lastFrame(AnimationKeyframePerformer body) throws Exception {
        synchronized (field(AnimationKeyframePerformer.class, "be").get(body)) {
            return waiting(body).lastKey();
        }
    }

    /**
     * Moves the clock to `to` and waits until the blender has given out every frame due by then. It looks and sends
     * under its own lock (BodyAnimationBapBlender.run), so what is not in its map any more has been received.
     */
    static void advance(double to, Clock clock, AnimationKeyframePerformer body) throws Exception {
        clock.now = Math.max(clock.now, to);
        Object blender = field(AnimationKeyframePerformer.class, "be").get(body);
        SortedMap<Integer, ID> waiting = waiting(body);
        while (true) {
            synchronized (blender) {
                if (waiting.headMap(Timer.getCurrentFrameNumber() + 1).isEmpty()) {
                    return;
                }
            }
            Thread.sleep(2);
        }
    }

    static Field field(Class<?> type, String name) throws Exception {
        Field field = type.getDeclaredField(name);
        field.setAccessible(true);
        return field;
    }

    /** The body's keyframes, in the order the performers receive them. */
    static void describe(List<Keyframe> keyframes, List<Row> rows) {
        Map<Hand, Integer> objects = new IdentityHashMap<Hand, Integer>();
        for (Keyframe keyframe : keyframes) {
            double time = keyframe.getOffset();
            String id = String.valueOf(keyframe.getId()).replaceAll("^(gazegenerator|restgenerator)_\\d+$", "$1")
                    + "\t";
            check(!(keyframe instanceof ShoulderKeyframe), "a shoulder keyframe");
            if (keyframe instanceof HeadKeyframe) {
                HeadKeyframe head = (HeadKeyframe) keyframe;
                rows.add(new Row("head", time, id + angle(head.sagittalTilt) + "\t" + angle(head.verticalTorsion) + "\t"
                        + angle(head.lateralRoll) + "\t" + head.getParameters().pwr));
            } else if (keyframe instanceof TorsoKeyframe) {
                TorsoKeyframe torso = (TorsoKeyframe) keyframe;
                check(!torso.getonlyshoulder(), "a torso keyframe for the shoulders only");
                List<String> rotations = new ArrayList<String>();
                for (String joint : new TreeSet<String>(torso._rotations.keySet())) {
                    rotations.add(joint + "=" + numbers(",", of(torso._rotations.get(joint))));
                }
                rows.add(new Row("torso", time, id + angle(torso.sagittalTilt) + "\t"
                        + angle(torso.verticalTorsion) + "\t" + angle(torso.lateralRoll) + "\t"
                        + torso.getParameters().pwr + "\t"
                        + (rotations.isEmpty() ? "-" : String.join(";", rotations))));
            } else if (keyframe instanceof GestureKeyframe) {
                GestureKeyframe gesture = (GestureKeyframe) keyframe;
                Hand hand = gesture.getHand();
                check(gesture.getTrajectoryType() == null, gesture.getId() + ": a trajectory");
                check(!gesture.isIsScript(), gesture.getId() + ": a script");
                check(hand.getPosition() instanceof UniformPosition, gesture.getId() + ": not a uniform position");
                if (!objects.containsKey(hand)) {
                    objects.put(hand, objects.size());
                }
                Quaternion wrist = hand.getWristOrientation();
                rows.add(new Row("hand", time, id + (gesture.getSide() == Side.LEFT ? "left" : "right") + "\t"
                        + hand.getHandShape() + "\t"
                        + numbers("\t", of(hand.getPosition())) + "\t"
                        + (wrist == null ? "-" : numbers(",", of(wrist))) + "\t"
                        + (hand.isWristOrientationGlobal() ? "global" : "local") + "\t" + hand.getOpenness() + "\t"
                        + gesture.getParameters().fld + "\t" + gesture.getParameters().pwr + "\t"
                        + gesture.getPhaseType() + "\t" + objects.get(hand)));
            }
        }
    }

    static double[] of(greta.core.signals.gesture.Position position) {
        return new double[] {position.getX(), position.getY(), position.getZ()};
    }

    static String angle(SpineDirection direction) {
        return direction.value + ":" + (direction.direction == null ? "-" : direction.direction);
    }

    // ---- quaternions ----

    static final int DRAWS = 50;

    /** Each line: method, tab, inputs, tab, result; the methods of util/math/Quaternion.java. */
    static List<String> math() {
        Random random = new Random(20261222);
        List<String> lines = new ArrayList<String>();
        List<Quaternion> some = new ArrayList<Quaternion>();
        for (int i = 0; i < DRAWS; i++) {
            some.add(quaternion(random));
        }
        some.add(new Quaternion());
        some.add(new Quaternion(new Vec3d(1, 0, 0), Math.PI));
        some.add(new Quaternion(new Vec3d(0, 1, 0), Math.PI));
        some.add(new Quaternion(new Vec3d(0, 0, 1), Math.PI));

        for (int i = 0; i < DRAWS; i++) {
            axisAngle(vector(random, 2), (random.nextDouble() - 0.5) * 4 * Math.PI, lines);
        }
        axisAngle(new Vec3d(0, 0, 0), 1, lines);
        axisAngle(new Vec3d(1, 0, 0), 0, lines);

        for (int i = 0; i < DRAWS; i++) {
            euler(degrees(random), degrees(random), degrees(random), lines);
        }
        for (float pitch : new float[] {90, -90, 0}) {
            euler(0, pitch, 0, lines);
            euler(30, pitch, 0, lines);
            euler(30, pitch, -45, lines);
        }

        for (Quaternion q : some) {
            lines.add("inverse\t" + numbers(" ", of(q)) + "\t" + numbers(" ", of(q.inverse())));
            eulerOf(q, lines);
        }
        for (float pitch : new float[] {90, -90, 89.9999f, -89.9999f, 89, -89}) { // gimbal lock, and next to it
            for (float roll : new float[] {0, 30, -120}) {
                Quaternion q = new Quaternion();
                q.fromEulerXYZByAngle(roll, pitch, 20);
                eulerOf(q, lines);
            }
        }

        for (int i = 0; i < some.size(); i++) {
            Quaternion a = some.get(i);
            Quaternion b = some.get((i + 1) % some.size());
            lines.add("mul\t" + numbers(" ", of(a)) + " " + numbers(" ", of(b)) + "\t"
                    + numbers(" ", of(Quaternion.multiplication(a, b))));
            for (boolean flip : new boolean[] {true, false}) {
                slerp(a, b, random.nextDouble(), flip, lines);
                slerp(a, b, 1.1, flip, lines); // EaseOutBack goes past 1
                slerp(a, nudged(a, random), random.nextDouble(), flip, lines);
                slerp(a, a, 0.3, flip, lines);
                slerp(a, new Quaternion(-a.x(), -a.y(), -a.z(), -a.w()), 0.3, flip, lines);
                slerp(a, b, 0, flip, lines);
                slerp(a, b, 1, flip, lines);
            }
        }

        // As ArmIKsolver makes its bases: Y along the bone, X across it and another direction, Z = X × Y.
        Vec3d[] original = basis(new Vec3d(0.02, 1, -0.01), new Vec3d(0.1, -1, 0.05));
        for (int i = 0; i < DRAWS; i++) {
            bases(basis(vector(random, 1), vector(random, 1)), original, lines);
        }
        Vec3d x = new Vec3d(1, 0, 0);
        Vec3d y = new Vec3d(0, 1, 0);
        Vec3d z = new Vec3d(0, 0, 1);
        Vec3d[] rest = {x, y, z};
        bases(rest, rest, lines);
        bases(new Vec3d[] {x, minus(y), minus(z)}, rest, lines); // half turns: no trace to divide by
        bases(new Vec3d[] {minus(x), y, minus(z)}, rest, lines);
        bases(new Vec3d[] {minus(x), minus(y), z}, rest, lines);
        for (Vec3d axis : new Vec3d[] {new Vec3d(1, 0.4, -0.3), new Vec3d(-0.3, 1, 0.4), new Vec3d(0.4, -0.3, 1)}) {
            for (double angle : new double[] {Math.PI, Math.PI - 0.001, Math.PI + 0.001}) { // and next to it
                Quaternion turn = new Quaternion(axis, angle);
                bases(new Vec3d[] {turn.rotate(x), turn.rotate(y), turn.rotate(z)}, rest, lines);
            }
        }
        Quaternion longer = new Quaternion(2, -4, 4, 8);
        lines.add("inverse\t" + numbers(" ", of(longer)) + "\t" + numbers(" ", of(longer.inverse())));
        return lines;
    }

    static Vec3d vector(Random random, double size) {
        return new Vec3d((random.nextDouble() * 2 - 1) * size, (random.nextDouble() * 2 - 1) * size,
                (random.nextDouble() * 2 - 1) * size);
    }

    static Quaternion quaternion(Random random) {
        return new Quaternion(vector(random, 1), (random.nextDouble() - 0.5) * 4 * Math.PI);
    }

    /** Closer than the 0.01 under which slerp is linear. */
    static Quaternion nudged(Quaternion q, Random random) {
        return Quaternion.multiplication(q, new Quaternion(vector(random, 1), random.nextDouble() * 0.2));
    }

    static float degrees(Random random) {
        return (float) (random.nextDouble() * 360 - 180);
    }

    static Vec3d minus(Vec3d v) {
        return new Vec3d(-v.x(), -v.y(), -v.z());
    }

    static Vec3d[] basis(Vec3d bone, Vec3d other) {
        bone.normalize();
        Vec3d across = Vec3d.cross3(bone, other);
        Vec3d third = Vec3d.cross3(across, bone);
        across.normalize();
        third.normalize();
        return new Vec3d[] {across, bone, third};
    }

    static void axisAngle(Vec3d axis, double angle, List<String> lines) {
        lines.add("from_axis_angle\t" + numbers(" ", of(axis)) + " " + angle + "\t"
                + numbers(" ", of(new Quaternion(axis, angle))));
    }

    static void euler(float roll, float pitch, float yaw, List<String> lines) {
        Quaternion q = new Quaternion();
        q.fromEulerXYZByAngle(roll, pitch, yaw);
        lines.add("from_euler_xyz\t" + numbers(" ", roll, pitch, yaw) + "\t" + numbers(" ", of(q)));
    }

    static void eulerOf(Quaternion q, List<String> lines) {
        lines.add("euler_xyz\t" + numbers(" ", of(q)) + "\t" + numbers(" ", of(q.getEulerAngleXYZ())));
    }

    static void slerp(Quaternion a, Quaternion b, double t, boolean flip, List<String> lines) {
        lines.add("slerp\t" + numbers(" ", of(a)) + " " + numbers(" ", of(b)) + " " + t + " " + flip + "\t"
                + numbers(" ", of(Quaternion.slerp(a, b, t, flip))));
    }

    static void bases(Vec3d[] to, Vec3d[] from, List<String> lines) {
        Quaternion q = new Quaternion();
        q.fromRotatedBasis(to[0], to[1], to[2], from[0], from[1], from[2]);
        lines.add("from_bases\t" + numbers(" ", of(to[0])) + " " + numbers(" ", of(to[1])) + " "
                + numbers(" ", of(to[2])) + " " + numbers(" ", of(from[0])) + " " + numbers(" ", of(from[1])) + " "
                + numbers(" ", of(from[2])) + "\t" + numbers(" ", of(q)));
    }

    // ---- data files ----

    static List<String> data(SymbolicConverter converter) throws Exception {
        List<String> lines = new ArrayList<String>();
        for (JointType joint : JointType.values()) {
            if (joint != JointType.null_joint) {
                lines.add("joint\t" + joint + "\t" + joint.rotationX.ordinal() + " " + joint.rotationY.ordinal() + " "
                        + joint.rotationZ.ordinal());
            }
        }
        for (Joint bone : converter.getOriginalSkeleton().getJoints()) {
            lines.add("bone\t" + bone.getName() + "\t" + numbers(" ", of(bone.getWorldPosition())));
        }
        HeadIntervals head = converter.getHeadIntervals();
        lines.add("head\tforward backward turn_left turn_right roll_left roll_right\t" + numbers(" ",
                head.sagittalDownMax, head.sagittalUpMax, head.verticalLeftMax, head.verticalRightMax,
                head.lateralLeftMax, head.lateralRightMax));
        TorsoIntervals torso = converter.getTorsoIntervals();
        lines.add("torso\tforward backward turn_left turn_right roll_left roll_right\t" + numbers(" ",
                torso.sagittalF, torso.sagittalB, torso.verticalL, torso.verticalR, torso.lateralL, torso.lateralR));
        HandShapeLibrary library =
                (HandShapeLibrary) field(SymbolicConverter.class, "_handshapelib").get(converter);
        TreeSet<String> names = new TreeSet<String>();
        for (HandShape shape : library.getAll()) {
            names.add(shape.getParamName());
        }
        for (String name : names) {
            for (Side side : new Side[] {Side.LEFT, Side.RIGHT}) {
                Map<String, Quaternion> joints = new TreeMap<String, Quaternion>(converter.getHandShape(name, side));
                List<String> rotations = new ArrayList<String>();
                for (Map.Entry<String, Quaternion> joint : joints.entrySet()) {
                    rotations.add(joint.getKey() + "=" + numbers(",", of(joint.getValue())));
                }
                lines.add("shape\t" + name + "\t" + side.toString().toLowerCase() + "\t"
                        + String.join(";", rotations));
            }
        }
        return lines;
    }

    // ---- arm IK ----

    /** A fourth mass that nothing pulls: counts the solver's loops, which it does not tell. */
    static class Counter extends Mass {
        int loops;

        Counter() {
            super("counter");
        }

        @Override
        public void applyConstraints() {
            loops++;
        }

        @Override
        public void move() {
        }
    }

    /**
     * First the joints' rest positions, then each line: side, target, openness (already scaled, as the solver takes
     * it), loops, shoulder, elbow.
     */
    @SuppressWarnings("unchecked")
    static List<String> ik(Skeleton skeleton) throws Exception {
        List<String> lines = new ArrayList<String>();
        for (String joint : new String[] {"HumanoidRoot", "l_shoulder", "l_elbow", "l_wrist", "r_shoulder", "r_elbow",
            "r_wrist"}) {
            Vec3d local = skeleton.getJoint(joint).getPosition();
            Vec3d world = skeleton.getJoint(joint).getWorldPosition();
            lines.add("joint\t" + joint + "\t" + numbers(" ", of(local)) + "\t" + numbers(" ", of(world)));
        }
        Random random = new Random(20261222);
        for (String side : new String[] {"left", "right"}) {
            String l = side.substring(0, 1);
            Vec3d shoulder = skeleton.getJoint(l + "_shoulder").getPosition();
            Vec3d elbow = skeleton.getJoint(l + "_elbow").getPosition();
            Vec3d wrist = skeleton.getJoint(l + "_wrist").getPosition();
            double length = Vec3d.substraction(shoulder, wrist).length();
            List<Vec3d> targets = new ArrayList<Vec3d>();
            for (int i = 0; i < 28; i++) {
                targets.add(Vec3d.addition(shoulder, vector(random, length)));
            }
            targets.add(new Vec3d(shoulder));
            targets.add(new Vec3d(elbow));
            targets.add(new Vec3d(wrist));
            for (double[] way : new double[][] {{0, 0, 1}, {0, 0, -1}, {0, 1, 0}, {0, -1, 0}, {1, 0, 0}, {-1, 0, 0}}) {
                targets.add(Vec3d.addition(shoulder, new Vec3d(way[0] * length, way[1] * length, way[2] * length)));
            }
            targets.add(new Vec3d(shoulder.x(), shoulder.y(), shoulder.z() + 10 * length));
            targets.add(new Vec3d(shoulder.x(), shoulder.y() - 0.01 * length, shoulder.z()));
            targets.add(new Vec3d(shoulder.x(), shoulder.y(), shoulder.z() + 0.5 * length));
            ArmIKsolver kept = solver(shoulder, elbow, wrist, side);
            for (int i = 0; i < targets.size(); i++) {
                double openness = i % 4 == 0 ? 0 : random.nextDouble() * length * 0.0362;
                ArmIKsolver solver = solver(shoulder, elbow, wrist, side);
                Counter counter = new Counter();
                ((ArrayList<Mass>) field(ArmIKsolver.class, "_massList").get(solver)).add(counter);
                solver.compute(new Vec3d(targets.get(i)), null, openness);
                kept.compute(new Vec3d(targets.get(i)), null, openness);
                String result = numbers(" ", of(solver.getRotations().get(0))) + "\t"
                        + numbers(" ", of(solver.getRotations().get(1)));
                check(result.equals(numbers(" ", of(kept.getRotations().get(0))) + "\t"
                        + numbers(" ", of(kept.getRotations().get(1)))), "the IK remembers its earlier targets");
                lines.add(side + "\t" + numbers(" ", of(targets.get(i))) + "\t" + openness + "\t" + counter.loops
                        + "\t" + result);
            }
        }
        return lines;
    }

    static ArmIKsolver solver(Vec3d shoulder, Vec3d elbow, Vec3d wrist, String side) {
        ArmIKsolver solver = new ArmIKsolver();
        solver.setOriginal(shoulder, elbow, wrist, side.intern()); // it compares the side with ==
        return solver;
    }
}
