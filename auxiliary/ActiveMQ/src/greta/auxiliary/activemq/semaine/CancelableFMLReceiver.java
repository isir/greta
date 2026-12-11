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
package greta.auxiliary.activemq.semaine;

import greta.auxiliary.activemq.TextReceiver;
import greta.auxiliary.activemq.WhiteBoard;
import greta.core.intentions.FMLTranslator;
import greta.core.intentions.Intention;
import greta.core.intentions.IntentionEmitter;
import greta.core.intentions.IntentionPerformer;
import greta.core.signals.CancelableSignalPerformer;
import greta.core.signals.Signal;
import greta.core.signals.SignalEmitter;
import greta.core.signals.SignalPerformer;
import greta.core.signals.gesture.GestureSignal;
import greta.core.util.CharacterManager;
import greta.core.util.Mode;
import greta.core.util.audio.Audio;
import greta.core.util.audio.AudioEmitter;
import greta.core.util.audio.AudioPerformer;
import greta.core.util.enums.CompositionType;
import greta.core.util.id.ID;
import greta.core.util.id.IDProvider;
import greta.core.util.log.Logs;
import greta.core.util.time.Timer;
import greta.core.util.xml.XML;
import greta.core.util.xml.XMLParser;
import greta.core.util.xml.XMLTree;
import java.util.ArrayList;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.CopyOnWriteArrayList;

/**
 * ActiveMQ FML Receiver that can also cancel a received request.
 * FMLs arrive on the FML topic; a cancel arrives on its own topic (own connection, so it is not queued behind
 * planning), body or "content-id" property = request id.
 */
public class CancelableFMLReceiver extends TextReceiver implements IntentionEmitter, SignalEmitter, AudioEmitter {

    private static final int MAX_REMEMBERED_IDS = 200;

    private final CharacterManager cm;
    private final List<IntentionPerformer> intentionPerformers = new CopyOnWriteArrayList<>();
    private final List<SignalPerformer> signalPerformers = new CopyOnWriteArrayList<>();
    private final List<AudioPerformer> audioPerformers = new CopyOnWriteArrayList<>();
    private final XMLParser fmlParser = XML.createParser();
    private final CancelReceiver cancelReceiver;
    private String restPose = "rest=along";

    // performers compare IDs by reference: keep the object given to the Planner
    private final Map<String, ID> ids = Collections.synchronizedMap(new LinkedHashMap<String, ID>() {
        @Override
        protected boolean removeEldestEntry(Map.Entry<String, ID> eldest) {
            return size() > MAX_REMEMBERED_IDS;
        }
    });
    private final Set<String> planning = ConcurrentHashMap.newKeySet();
    private final Set<String> cancelled = ConcurrentHashMap.newKeySet();

    public CancelableFMLReceiver(CharacterManager cm) {
        this(WhiteBoard.DEFAULT_ACTIVEMQ_HOST, WhiteBoard.DEFAULT_ACTIVEMQ_PORT, "greta.input.FML", cm);
    }

    public CancelableFMLReceiver(String host, String port, String topic, CharacterManager cm) {
        super(host, port, topic);
        this.cm = cm;
        fmlParser.setValidating(false);
        cancelReceiver = new CancelReceiver(host, port, "greta.input.cancel");
    }

    @Override
    protected void onMessage(String content, Map<String, Object> properties) {
        XMLTree fml = fmlParser.parseBuffer(content);
        if (fml == null) {
            return;
        }
        String fmlId = fml.hasAttribute("id") ? fml.getAttribute("id") : "fml_1";
        Mode mode = FMLTranslator.getDefaultFMLMode();
        if (fml.hasAttribute("composition")) {
            mode.setCompositionType(fml.getAttribute("composition"));
        }
        if (fml.hasAttribute("reaction_type")) {
            mode.setReactionType(fml.getAttribute("reaction_type"));
        }
        if (fml.hasAttribute("reaction_duration")) {
            mode.setReactionDuration(fml.getAttribute("reaction_duration"));
        }
        if (fml.hasAttribute("social_attitude")) {
            mode.setSocialAttitude(fml.getAttribute("social_attitude"));
        }
        for (XMLTree child : fml.getChildrenElement()) {
            if (child.isNamed("bml") && child.hasAttribute("id")) {
                mode.setBml_id(child.getAttribute("id"));
            }
        }
        List<Intention> intentions = FMLTranslator.FMLToIntentions(fml, cm);
        Object contentId = fml.hasAttribute("id") ? fml.getAttribute("id") : properties.get("content-id");
        String requestId = contentId == null ? "FMLReceiver" : contentId.toString();
        ID id = IDProvider.createID(requestId);
        id.setFmlID(fmlId);
        ids.put(requestId, id);
        planning.add(requestId);
        try {
            for (IntentionPerformer performer : intentionPerformers) {
                performer.performIntentions(intentions, id, mode);
            }
        } finally {
            planning.remove(requestId);
        }
        if (cancelled.remove(requestId)) {
            cancelNow(requestId, id);
        }
    }

    private void cancel(String requestId) {
        ID id = ids.get(requestId);
        if (id == null) {
            Logs.warning("CancelableFMLReceiver: unknown request " + requestId);
            return;
        }
        if (planning.contains(requestId)) {
            cancelled.add(requestId);
            // planning may have ended in between
            if (!planning.contains(requestId) && cancelled.remove(requestId)) {
                cancelNow(requestId, id);
            }
            return;
        }
        cancelNow(requestId, id);
    }

    private synchronized void cancelNow(String requestId, ID id) {
        long t0 = System.nanoTime();
        for (SignalPerformer sp : signalPerformers) {
            if (sp instanceof CancelableSignalPerformer) {
                ((CancelableSignalPerformer) sp).cancelSignalsById(id);
            }
        }
        // replace mode: clears lips and face, blends the body to the rest pose
        ID cancelId = IDProvider.createID("cancel-" + requestId);
        List<Signal> signals = new ArrayList<>(1);
        if (restPose != null && !restPose.isEmpty()) {
            GestureSignal rest = new GestureSignal("cancelRestPose");
            rest.setReference(restPose);
            rest.getStart().setValue(0);
            signals.add(rest);
        }
        for (SignalPerformer sp : signalPerformers) {
            sp.performSignals(signals, cancelId, new Mode(CompositionType.replace));
        }
        // a replace audio ends the one playing
        Audio silence = Audio.getEmptyAudio();
        silence.setTime(Timer.getTime());
        List<Audio> audios = new ArrayList<>(1);
        audios.add(silence);
        for (AudioPerformer ap : audioPerformers) {
            ap.performAudios(audios, cancelId, new Mode(CompositionType.replace));
        }
        Logs.info(String.format("CancelableFMLReceiver: %s cancelled in %.1f ms", requestId, (System.nanoTime() - t0) / 1e6));
    }

    private class CancelReceiver extends TextReceiver {

        CancelReceiver(String host, String port, String topic) {
            super(host, port, topic);
        }

        @Override
        protected void onMessage(String content, Map<String, Object> properties) {
            String requestId = content == null ? "" : content.trim();
            if (requestId.isEmpty() && properties.get("content-id") != null) {
                requestId = properties.get("content-id").toString();
            }
            if (!requestId.isEmpty()) {
                cancel(requestId);
            }
        }
    }

    @Override
    public synchronized void setURL(String host, String port) {
        super.setURL(host, port);
        if (cancelReceiver != null) {
            cancelReceiver.setURL(host, port);
        }
    }

    public String getCancelTopic() {
        return cancelReceiver.getTopic();
    }

    public void setCancelTopic(String topic) {
        cancelReceiver.setTopic(topic);
    }

    public String getRestPose() {
        return restPose;
    }

    public void setRestPose(String restPose) {
        this.restPose = restPose;
    }

    @Override
    public void addIntentionPerformer(IntentionPerformer performer) {
        if (performer != null) {
            intentionPerformers.add(performer);
        }
    }

    @Override
    public void removeIntentionPerformer(IntentionPerformer performer) {
        intentionPerformers.remove(performer);
    }

    @Override
    public void addSignalPerformer(SignalPerformer performer) {
        if (performer != null) {
            signalPerformers.add(performer);
        }
    }

    @Override
    public void removeSignalPerformer(SignalPerformer performer) {
        signalPerformers.remove(performer);
    }

    @Override
    public void addAudioPerformer(AudioPerformer performer) {
        if (performer != null) {
            audioPerformers.add(performer);
        }
    }

    @Override
    public void removeAudioPerformer(AudioPerformer performer) {
        audioPerformers.remove(performer);
    }
}
