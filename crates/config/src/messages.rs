pub(crate) fn defaults() -> Vec<String> {
    VIMUTTI_MESSAGES
        .iter()
        .chain(STRETCHLY_MESSAGES)
        .map(|message| (*message).into())
        .collect()
}

const VIMUTTI_MESSAGES: &[&str] = &[
    "Breathing in, I am aware of my in-breath.\nBreathing out, I am aware of my out-breath.",
    "Breathing in, I calm my body.\nBreathing out, I feel ease.",
    "Breathing in, I smile to my body.\nBreathing out, I release the tension in my body. ",
    "Breathing in, I am aware of the pain in me.\nBreathing out, I embrace the pain in me.",
    "Breathing in, I am aware of my feelings.\nBreathing out, I calm my feelings.",
    "Breathing in, I observe the impermanent nature of all things.\nBreathing out, I observe the non-desire nature of all things.",
    "Breathing in, I observe the unborn and undying nature of all things.\nBreathing out, I observe letting go.",
    "Breathing in, I dwell in the present moment.\nBreathing out, I know it is a wonderful moment.",
    "Breathing in, I have arrived.\nBreathing out, I am home.",
    "Breathing in, I acknowledge I'm gonna die one day.\nBreathing out, I am alive here and now.",
];

// These messages come from Stretchly under the BSD-2-Clause license.
// See THIRD_PARTY_NOTICES.md for the copyright and license notice.
const STRETCHLY_MESSAGES: &[&str] = &[
    "Go grab a glass of water.",
    "Close your eyes and take few deep breaths.",
    "Is your sitting posture correct?",
    "Slowly turn head to side and hold for 10 seconds.",
    "Refocus your eyes on an object at least 20 meters away.",
    "Take a moment to think about something you appreciate.",
    "Take a moment to smile at being alive.",
    "A truly ergonomic workstation is one that you regularly push away from.",
    "Close your eyes and simply notice whatever arises in current moment, without judgement.",
    "If you need help, ask for it.",
    "Do one thing at a time.",
    "Is your attention spent wisely?",
    "Change your sitting posture.",
    "Expose your eyes to natural light.",
    "Shake your hands out to get some relief.",
    "Sit tall, arms hanging at your sides, and slowly rotate neck in one direction in a large circle.",
    "Stand tall and slowly tilt your head toward the shoulder using the same hand until you feel a stretch.",
    "Stand tall with your arms by your side. Squeeze your shoulder blades together and hold.",
    "Stand tall with your arms raised along your shoulders. Move hands slightly behind your back, hold for a second and return.",
    "Sit on the edge of your chair, twist your torso to one side and hold for 10-15 seconds. Repeat on the other side.",
    "Stand up and put one foot on a nearby object, like a chair or step stool. Keep your knee bent and hold for 10-15 seconds. Repeat with the other foot.",
    "Stand with your feet shoulder-width apart, lower your body down as if you were sitting back into a chair, then stand back up. Repeat several times.",
    "Stand with your back and hands on a wall, then slowly move your arms up and down as if you were making snow angels.",
    "Stand facing a wall and place your hands on it, then do several push-ups.",
    "Sit on the edge of your chair and extend one leg straight out in front of you, holding for 10-15 seconds. Repeat with the other leg.",
    "Stand facing a wall, put one foot back and the other foot forward, then lean into the wall. Repeat with the other leg.",
    "Hold one arm straight up, then use the other arm to gently push the elbow of the first arm towards your head. Hold for 10-15 seconds. Repeat with the other arm.",
    "Tilt your head to one side, then to the other side, and then gently tilt it forward and backward.",
    "Reach one arm across your chest, hold onto the elbow with the other hand, and gently pull it in towards your chest. Repeat with the other arm.",
    "Stand up, put one foot on a nearby object, like a chair or step stool, and reach down to touch your toes. Repeat with the other leg.",
    "Stand in a doorway and place one arm on each side of the doorway, then gently lean forward until you feel a stretch in your chest.",
    "Sit on the edge of a chair or on the floor, and place the soles of your feet together, gently pressing down with your elbows to stretch your inner thighs.",
    "Do you find it hard to take a break alone? Try to do it with a co-worker. Aside from making it easier to stick to breaks, you will have a chance to get to know them better. Taking breaks together increases productivity.",
    "Do you ever notice how your brain can figure things out by itself? All it takes is to step away from the computer and take a break to think about something totally unrelated.",
    "Rest is a key component in ensuring the performance of the musculoskeletal system. Frequent breaks can decrease the duration of a task and help lower the exposure to ergonomic injury risk.",
    "Research studies suggest that mindfulness-based exercises help decrease anxiety, depression, stress, and pain, and help improve general health, mental health, and quality of life. Not sure how to start? There are numerous apps to help you out.",
    "Looking at screens for a long time causes you to blink less, thus exposing your eyes to the air. Blink rapidly for a few seconds to refresh the tear film and clear dust from the eye surface.",
    "There are a lot of ways you can exercise within your office. Try marching in place or doing desk push-ups.",
    "Are you daydreaming or having trouble focusing? It is a sign that you need to take a break.",
    "How about taking a no-tech walk?",
    "Emerging research shows that sitting for long periods of time contributes to risk of metabolic syndrome, heart attack and stroke risk and overall death risk, among others. Taking regular walking breaks can help your circulation, working to counteract some of those problems.",
    "Take your time and eat some fruit. Slowly. Notice the flavor, the texture, the freshness.",
    "Walk to the farthest bathroom in the worksite facility when going to the restroom.",
    "Going on coffee break? Consider doing a 5-minute walk every time you go for one.",
    "In a study of healthy volunteers, NIH researchers found that taking short breaks, early and often, may help our brains learn new skills.",
    "Evidence suggests small amounts of regular exercise can bring dramatic health benefits, including measurably reducing stress.",
    "Have you found your stretch-ly-routine? Do not forget to repeat it for more than once to better fight effects of prolonged sitting.",
    "Extend your arms with the palms facing towards you, then slowly rotate the hands four times clockwise, then four times counter-clockwise.",
    "Join your hands behind your head, then lift them together up above your head ending with your palms facing upward.",
    "For every thirty minutes of stagnation, you should have at least one minute of stimulation.",
    "This workout packs in a full-body exercise routine in a fraction of the time. But as with any exercise, be careful. There are numerous apps to get you started.",
    "Raise your pulse rate to 120 beats per minute for 20 straight minutes four or five times a week doing anything you enjoy. Regularly raising your heart rate results in improved cardiovascular health.",
    "Studies have shown that stair climbing, which is considered vigorous-intensity physical activity, burns more calories per minute than jogging.",
    "Art therapy is known to have great mental health benefits, especially when it comes to stress management. How about writing a quick poem, taking a picture or painting something small?",
    "A clean space helps your focus at work and is often linked to positive emotions like happiness.",
    "Nature is linked to positive emotions and decreased stress and anxiety. Whenever possible, try to take your daily lunch break outside, surrounded by some greenery.",
    "If you use public transport regularly, you can stand instead of sitting. If it is possible, try to replace as many of your daily trips as possible with walking or cycling.",
    "Yawning can be really helpful, as it produces tears to help moisten and lubricate the eyes.",
    "Hold one finger close to the eye and focus on it. Slowly move the finger away, focus far into the distance and then back to the finger. Bring the finger back and focus on something far away.",
    "While seated, brace elbows on the desk and close to the desk edge. Let your weight fall forward and cup hands over eyes. Close your eyes and inhale slowly through nose and hold for few seconds. Continue deep breathing.",
    "Squeeze a pair of balled-up socks or a soft rubber ball, hold for 5 seconds. Repeat whole process a few times.",
    "Emerging research suggests potential for use of controlled slow breathing techniques as a means of optimising physiological parameters that appear to be associated with health and longevity.",
    "Close your eyes and imagine yourself in a peaceful and calming place, such as a beach or a forest, focusing on the sights, sounds, and sensations of that environment.",
    "Try the 5-4-3-2-1 Grounding Technique: Identify 5 things you can see, 4 things you can touch, 3 things you can hear, 2 things you can smell, and 1 thing you can taste.",
];

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn default_catalog_is_nonempty_and_unique() {
        let messages = defaults();
        let unique: HashSet<_> = messages.iter().collect();

        assert!(!messages.is_empty());
        assert_eq!(unique.len(), messages.len());
    }
}
