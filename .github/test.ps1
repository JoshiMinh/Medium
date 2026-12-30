# Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only
#
# Runs the tests as a build server can: GitHub's Windows runners have no GPU and no sound device.
# The app draws with Windows' software renderer, which is far too slow to play video on time, and
# videos are decoded by the processor. The tests left out below therefore only run on a real
# computer, with `cargo test --workspace`. Run that before a release.

#Requires -Version 7
$ErrorActionPreference = 'Stop'

$skipped = [ordered]@{
    'Needs a sound device' = @(
        'output::tests::the_default_device_also_opens_by_its_own_name'
        'plays_sound_without_video'
        'faster_and_slower_sound_plays_to_its_end'
        'opens_another_file_while_one_plays'
    )
    'Needs a video decoder in hardware' = @(
        'h264_matches_software'
        'av1_matches_software'
        'hevc_10_bit_matches_software'
        'a_seek_matches_software'
        'changing_the_decoder_loses_and_repeats_nothing'
        'hardware_pictures_stay_on_the_gpu'
        'hardware_keeps_closed_captions'
    )
    # It would return early anyway, and look as if it had passed.
    'Needs an NVIDIA GPU' = @(
        'plays_a_file_that_breaks_the_decoder'
    )
    # Each passes on a computer with a GPU, also without a sound device. Drawn in software, video
    # falls seconds behind the times at which the test acts or looks.
    'Needs a GPU to play on time' = @(
        'a_higher_speed_covers_more_of_the_file'
        'a_pause_stops_pictures_and_sound'
        'a_picture_replaces_a_video_and_the_other_way_round'
        'a_playlist_goes_on_by_itself_and_passes_over_what_is_missing'
        'a_playlist_goes_on_inside_a_film'
        'a_sound_track_can_end_before_the_video'
        'a_video_that_plays_can_be_deleted_and_brought_back'
        'a_video_that_starts_by_itself_starts_at_its_beginning'
        'another_sound_track_does_not_stop_the_picture'
        'changes_of_speed_keep_sound_and_pictures_together'
        'moving_pictures_repeat_until_paused'
        'music_goes_on_with_the_next_song'
        'playing_on_after_a_pause_loses_nothing'
        'plays_again_after_the_end'
        'plays_every_picture_of_a_video'
        'songs_can_be_repeated_and_shuffled'
        'styled_subtitles_beside_a_video_follow_every_change'
        'styled_subtitles_move_with_the_pictures'
        'the_next_video_can_start_by_itself'
        'videos_in_a_playlist_go_on'
    )
    # These passed with sixteen processors and failed with four, as a runner has. The run with four
    # was stopped before its end, so there may be more of them.
    'Too slow in software on four processors' = @(
        'a_picture_can_be_enlarged_and_turned'
        'a_seek_at_another_speed_shows_the_exact_picture'
        'a_seek_while_playing_leaves_no_silence'
        'files_are_deleted_renamed_and_moved_and_that_can_be_undone'
        'private_mode_and_a_history_that_is_off_record_nothing'
    )
    # Software drew only a few pictures of each video on a runner with four processors.
    'Too slow in software to play, step or repeat' = @(
        'a_video_goes_on_where_it_was_stopped'
        'playing::a_minimised_window_plays_sound_without_decoding_pictures'
        'playing::a_part_between_two_points_repeats'
        'playing::a_silent_video_and_a_seek_come_back_with_the_right_picture'
        'playing::a_step_pauses_and_playback_goes_on_from_the_picture'
        'playing::steps_backwards_in_every_kind_of_container'
        'playing::steps_through_the_pictures_of_a_paused_video'
    )
}

$skip = foreach ($reason in $skipped.Keys) {
    Write-Host "Skipped, $($reason.ToLower()):"
    foreach ($name in $skipped[$reason]) {
        Write-Host "  $name"
        '--skip', $name
    }
}

$env:MEDIUM_SOFTWARE_GPU = '1'
# One at a time: the software renderer takes the whole processor, and drawing several windows at
# once has crashed it.
cargo test --workspace --locked --no-fail-fast -- --test-threads=1 --exact @skip
exit $LASTEXITCODE
