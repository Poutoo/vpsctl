<script setup lang="ts">
import { useRoute } from "vue-router";
import ClaudeSettings from "../components/features/ClaudeSettings.vue";
import PreferenceSettings from "../components/features/PreferenceSettings.vue";
import ProfileSettings from "../components/features/ProfileSettings.vue";

const route = useRoute();
</script>

<template>
  <PreferenceSettings v-if="route.params.tab === 'preferences'" />
  <ClaudeSettings v-else-if="route.params.tab === 'claude'" />
  <ProfileSettings v-else />
</template>
