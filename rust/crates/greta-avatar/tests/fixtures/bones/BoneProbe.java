import greta.auxiliary.player.ogre.agent.autodesk.AutodeskAgent;
import greta.core.animation.mpeg4.MPEG4Animatable;
import greta.core.animation.mpeg4.bap.BAPFrame;
import greta.core.animation.mpeg4.fap.FAPFrame;
import java.io.PrintWriter;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import vib.auxiliary.player.ogre.natives.Bone;
import vib.auxiliary.player.ogre.natives.Quaternion;
import vib.auxiliary.player.ogre.natives.SceneManager;
import vib.auxiliary.player.ogre.natives.SceneNode;
import vib.auxiliary.player.ogre.natives.SkeletonInstance;
import vib.auxiliary.player.ogre.natives.Vector3;

/**
 * What Greta's own AutodeskAgent makes of FAP and BAP: the character's bones. record.py says how the files read.
 *
 *     BoneProbe SKELETON FRAMES OUT
 */
public class BoneProbe {
    /** Less than this is the noise of single precision, not a movement. */
    private static final double MOVED = 1e-6;

    private static FAPFrame face;
    private static BAPFrame body;

    public static void main(String[] args) throws Exception {
        List<String> skeleton = Files.readAllLines(Paths.get(args[0]), StandardCharsets.UTF_8);
        try (PrintWriter out = new PrintWriter(args[2], "UTF-8")) {
            load(skeleton);
            float[][] file = pose();
            AutodeskAgent agent = agent();
            float[][] start = pose();
            line(out, "start");
            changes(out, file, start);
            for (String request : Files.readAllLines(Paths.get(args[1]), StandardCharsets.UTF_8)) {
                String[] words = request.split(" ");
                // "kept" frames follow each other on one agent, each other frame gets a new one.
                if (!words[1].startsWith("kept-") || words[1].equals("kept-0")) {
                    load(skeleton);
                    agent = agent();
                }
                for (int i = 2; i < words.length; i++) {
                    int is = words[i].indexOf('=');
                    int channel = Integer.parseInt(words[i].substring(1, is));
                    int value = Integer.parseInt(words[i].substring(is + 1));
                    if (words[i].charAt(0) == 'f') {
                        face.applyValue(channel, value);
                    } else {
                        body.applyValue(channel, value);
                    }
                }
                agent.update();
                line(out, request);
                Vector3 at = agent.getAgentNode().getPosition();
                line(out, "agent " + (float) at.getx() + " " + (float) at.gety() + " " + (float) at.getz());
                changes(out, start, pose());
            }
        }
    }

    private static void line(PrintWriter out, String text) {
        out.print(text + "\n");
    }

    private static void load(List<String> skeleton) {
        SkeletonInstance.BONES.clear();
        Map<String, Bone> known = new HashMap<String, Bone>();
        for (String line : skeleton) {
            String[] cells = line.split("\t");
            double[] v = new double[10];
            for (int i = 0; i < 10; i++) {
                v[i] = Double.parseDouble(cells[2 + i]);
            }
            Bone bone = new Bone(cells[0], known.get(cells[1]), new Vector3(v[4], v[5], v[6]),
                    new Quaternion(v[3], v[0], v[1], v[2]), new Vector3(v[7], v[8], v[9]));
            known.put(cells[0], bone);
            SkeletonInstance.BONES.add(bone);
        }
    }

    private static AutodeskAgent agent() {
        face = new FAPFrame();
        body = new BAPFrame();
        AutodeskAgent agent = new AutodeskAgent("probe", new SceneNode(), new SceneManager(), "body.mesh");
        agent.setMPEG4Animatable(new MPEG4Animatable(null, false) {
            @Override
            public FAPFrame getCurrentFAPFrame() {
                return face;
            }

            @Override
            public BAPFrame getCurrentBAPFrame() {
                return body;
            }
        });
        return agent;
    }

    private static float[][] pose() {
        List<float[]> pose = new ArrayList<float[]>();
        for (Bone bone : SkeletonInstance.BONES) {
            Quaternion q = bone.getOrientation();
            Vector3 p = bone.getPosition();
            Vector3 s = bone.getScale();
            pose.add(new float[] {
                (float) q.getx(), (float) q.gety(), (float) q.getz(), (float) q.getw(),
                (float) p.getx(), (float) p.gety(), (float) p.getz(),
                (float) s.getx(), (float) s.gety(), (float) s.getz()});
        }
        return pose.toArray(new float[0][]);
    }

    private static void changes(PrintWriter out, float[][] before, float[][] after) {
        for (int i = 0; i < before.length; i++) {
            String line = part("r", before[i], after[i], 0, 4) + part("p", before[i], after[i], 4, 7)
                    + part("s", before[i], after[i], 7, 10);
            if (!line.isEmpty()) {
                line(out, SkeletonInstance.BONES.get(i).getName() + line);
            }
        }
    }

    private static String part(String name, float[] before, float[] after, int from, int to) {
        boolean moved = false;
        StringBuilder text = new StringBuilder(" " + name);
        for (int i = from; i < to; i++) {
            moved |= !(Math.abs(after[i] - before[i]) <= MOVED);
            text.append(' ').append(after[i]);
        }
        return moved ? text.toString() : "";
    }
}
