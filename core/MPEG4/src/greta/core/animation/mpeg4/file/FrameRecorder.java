/*
 * This file is part of Greta.
 *
 * Greta is free software: you can redistribute it and/or modify
 * it under the terms of the GNU Lesser General Public License as published by
 * the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 *
 * Greta is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU Lesser General Public License for more details.
 *
 * You should have received a copy of the GNU Lesser General Public License
 * along with Greta.  If not, see <https://www.gnu.org/licenses/>.
 *
 */
package greta.core.animation.mpeg4.file;

import greta.core.animation.mpeg4.bap.BAPFrame;
import greta.core.animation.mpeg4.bap.BAPFramePerformer;
import greta.core.animation.mpeg4.fap.FAPFrame;
import greta.core.animation.mpeg4.fap.FAPFramePerformer;
import greta.core.util.Mode;
import greta.core.util.animationparameters.AnimationParametersFrame;
import greta.core.util.audio.Audio;
import greta.core.util.audio.AudioPerformer;
import greta.core.util.id.ID;
import greta.core.util.log.Logs;
import java.io.BufferedWriter;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.OutputStreamWriter;
import java.io.Writer;
import java.nio.charset.StandardCharsets;
import java.util.Collections;
import java.util.List;

/**
 * Records every FAP frame, BAP frame and audio it receives into a single
 * output directory, so a run can be checked or compared without a renderer.
 * <p>
 * Contents of the directory (recreated at the first frame received):
 * <ul>
 * <li>{@code faps.tsv} and {@code baps.tsv}: one line per frame, appended in
 * order of arrival, with the columns {@code request_id}, {@code frame}
 * (Greta's absolute frame number), {@code mask} and {@code values}
 * (space-separated, as in Greta's .fap/.bap files);</li>
 * <li>{@code audio_NNN_<request_id>.wav}: each audio received, numbered in
 * order of arrival.</li>
 * </ul>
 * Unlike FAPFileWriter, which overwrites its file at every call (Lip Blender
 * sends one frame at a time), nothing is lost here.
 */
public class FrameRecorder implements FAPFramePerformer, BAPFramePerformer, AudioPerformer {

    private static final String HEADER = "request_id\tframe\tmask\tvalues\n";

    private String outputDirectory = "output/headless";
    private Writer fapWriter;
    private Writer bapWriter;
    private int audioCount;
    private boolean started;

    public synchronized String getOutputDirectory() {
        return outputDirectory;
    }

    /**
     * Changes the output directory. The next frame received starts a new
     * recording there (previous {@code faps.tsv}/{@code baps.tsv} replaced).
     */
    public synchronized void setOutputDirectory(String outputDirectory) {
        if (outputDirectory == null || outputDirectory.trim().isEmpty()) {
            return;
        }
        close();
        this.outputDirectory = outputDirectory.trim();
    }

    @Override
    public synchronized void performFAPFrames(List<FAPFrame> frames, ID requestId) {
        if (frames == null || frames.isEmpty()) {
            return;
        }
        start();
        write(fapWriter, frames, requestId, "faps.tsv");
    }

    @Override
    public synchronized void performFAPFrame(FAPFrame frame, ID requestId) {
        if (frame != null) {
            performFAPFrames(Collections.singletonList(frame), requestId);
        }
    }

    @Override
    public synchronized void performBAPFrames(List<BAPFrame> frames, ID requestId) {
        if (frames == null || frames.isEmpty()) {
            return;
        }
        start();
        write(bapWriter, frames, requestId, "baps.tsv");
    }

    @Override
    public synchronized void performAudios(List<Audio> audios, ID requestId, Mode mode) {
        if (audios == null || audios.isEmpty()) {
            return;
        }
        start();
        for (Audio audio : audios) {
            if (audio == null) {
                continue;
            }
            String name = String.format("audio_%03d_%s.wav", audioCount++, safe(requestId));
            audio.save(new File(outputDirectory, name));
        }
    }

    private void start() {
        if (started) {
            return;
        }
        started = true;
        File dir = new File(outputDirectory);
        if (!dir.isDirectory() && !dir.mkdirs()) {
            Logs.error(getClass().getName() + " : cannot create directory " + dir.getAbsolutePath());
            return;
        }
        File[] oldAudios = dir.listFiles((d, name) -> name.startsWith("audio_") && name.endsWith(".wav"));
        if (oldAudios != null) {
            for (File f : oldAudios) {
                f.delete();
            }
        }
        fapWriter = open(new File(dir, "faps.tsv"));
        bapWriter = open(new File(dir, "baps.tsv"));
        audioCount = 0;
        Logs.info(getClass().getName() + " : recording to " + dir.getAbsolutePath());
    }

    private Writer open(File file) {
        try {
            Writer w = new BufferedWriter(new OutputStreamWriter(new FileOutputStream(file, false), StandardCharsets.UTF_8));
            w.write(HEADER);
            w.flush();
            return w;
        } catch (IOException ex) {
            Logs.error(getClass().getName() + " : cannot open " + file.getAbsolutePath() + " : " + ex.getMessage());
            return null;
        }
    }

    private void write(Writer writer, List<? extends AnimationParametersFrame> frames, ID requestId, String name) {
        if (writer == null) {
            return;
        }
        String id = String.valueOf(requestId);
        try {
            for (AnimationParametersFrame frame : frames) {
                // "mask\nframe values\n", see AnimationParametersFrame.AnimationParametersFrame2String
                String[] lines = frame.AnimationParametersFrame2String().split("\n");
                String mask = lines.length > 0 ? lines[0].trim() : "";
                String values = "";
                if (lines.length > 1) {
                    String line = lines[1].trim();
                    int space = line.indexOf(' ');
                    values = space < 0 ? "" : line.substring(space + 1);
                }
                writer.write(id + "\t" + frame.getFrameNumber() + "\t" + mask + "\t" + values + "\n");
            }
            writer.flush();
        } catch (IOException ex) {
            Logs.error(getClass().getName() + " : cannot write " + name + " : " + ex.getMessage());
        }
    }

    private void close() {
        for (Writer w : new Writer[]{fapWriter, bapWriter}) {
            if (w != null) {
                try {
                    w.close();
                } catch (IOException ignored) {
                }
            }
        }
        fapWriter = null;
        bapWriter = null;
        started = false;
    }

    private static String safe(ID requestId) {
        return String.valueOf(requestId).replaceAll("[^A-Za-z0-9._-]", "_");
    }
}
